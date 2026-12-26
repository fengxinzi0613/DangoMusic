#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]
#![allow(dead_code)]

//! Dango Music · Windows 桌面播放器
mod art;
#[cfg(debug_assertions)]
mod fixture;
mod queue;
mod single_instance;
mod spatial;
mod tray;
mod ui;

use queue::Queue;
use ui::{Page, Shell};
mod lyrics;
mod netease;
mod player;
mod playback_lookup;

use eframe::egui;
use lyrics::Lyrics;
use netease::{fmt_ms, Account, Client, Playlist, Track};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, atomic::{AtomicU64, Ordering}};
use std::time::{Duration, Instant};

const BG: egui::Color32 = egui::Color32::from_rgb(12, 18, 30);
const PANEL: egui::Color32 = egui::Color32::from_rgb(19, 27, 44);
const PANEL2: egui::Color32 = egui::Color32::from_rgb(24, 34, 54);
const TEXT: egui::Color32 = egui::Color32::from_rgb(228, 234, 246);
const DIM: egui::Color32 = egui::Color32::from_rgb(139, 152, 175);
const ACCENT: egui::Color32 = egui::Color32::from_rgb(255, 92, 138);

fn log_line(msg: &str) {
    let dir = config_dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("dango-rust.log"))
    {
        use std::io::Write;
        let _ = writeln!(f, "{}", msg);
    }
}

struct FileLogger;

impl log::Log for FileLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Info
    }
    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(std::env::temp_dir().join("dango-music-rust.log"))
            {
                let _ = writeln!(f, "{} {} {}", record.level(), record.target(), record.args());
            }
        }
    }
    fn flush(&self) {}
}
static FILE_LOGGER: FileLogger = FileLogger;

fn config_dir() -> PathBuf {
    if let Ok(p) = std::env::var("DANGO_CONFIG_DIR") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    let home = std::env::var("USERPROFILE").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".dangomusic")
}

fn cookie_path() -> PathBuf {
    config_dir().join("netease_cookie.txt")
}

/// 找得到能写进去的配置目录：默认 ~/.dangomusic；受限环境下退到 LOCALAPPDATA 或 TEMP。
fn writable_config_dir() -> PathBuf {
    let mut candidates = vec![config_dir()];
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        candidates.push(PathBuf::from(local).join("DangoMusicRust"));
    }
    candidates.push(std::env::temp_dir().join("dango-music-rust"));
    for c in &candidates {
        if std::fs::create_dir_all(c).is_ok() {
            let probe = c.join(".write-test");
            if std::fs::write(&probe, b"ok").is_ok() {
                let _ = std::fs::remove_file(&probe);
                return c.clone();
            }
        }
    }
    config_dir()
}

fn read_cookie() -> String {
    let mut s = std::fs::read_to_string(cookie_path())
        .unwrap_or_default()
        .trim()
        .to_string();
    if s.is_empty() {
        s = std::fs::read_to_string(writable_config_dir().join("netease_cookie.txt"))
            .unwrap_or_default()
            .trim()
            .to_string();
    }
    if s.is_empty() {
        String::new()
    } else if !s.contains('=') {
        format!("MUSIC_U={}", s)
    } else {
        s
    }
}

fn save_cookie(cookie: &str) {
    let p = cookie_path();
    if let Some(parent) = p.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&p, cookie);
    let alt = writable_config_dir().join("netease_cookie.txt");
    if alt != p {
        let _ = std::fs::write(&alt, cookie);
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Settings {
    #[serde(default = "default_true")]
    desktop_lyrics: bool,
    #[serde(default = "default_true")]
    spatial: bool,
    #[serde(default = "default_volume")]
    volume: f32,
    #[serde(default)]
    mode: queue::Mode,
    #[serde(default = "default_true")]
    translation: bool,
    #[serde(default)]
    advance_ms: i32,
}
fn default_true() -> bool {
    true
}
fn default_volume() -> f32 {
    0.8
}
impl Default for Settings {
    fn default() -> Self {
        Settings {
            desktop_lyrics: true,
            spatial: true,
            volume: default_volume(),
            mode: queue::Mode::default(),
            translation: true,
            advance_ms: 0,
        }
    }
}
impl Settings {
    fn load() -> Self {
        let p = writable_config_dir().join("rust-settings.json");
        std::fs::read_to_string(p)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    fn save(&self) {
        let p = writable_config_dir().join("rust-settings.json");
        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(p, s);
        }
    }
}

enum Msg {
    Account(u64, Result<Account, String>),
    MyPlaylists(u64, Vec<Playlist>),
    RecPlaylists(Result<Vec<Playlist>, String>),
    Tracks {
        req: u64,
        result: Result<Vec<Track>, String>,
    },
    Tray(tray::Action),
    OverlayFailed(String),
    PlayProgress {
        req: u64,
        status: String,
    },
    PlayReady {
        req: u64,
        track: Track,
        path: PathBuf,
        trial: bool,
    },
    PlayErr {
        req: u64,
        msg: String,
    },
    Lyric {
        req: u64,
        track_id: i64,
        lyrics: Option<Lyrics>,
    },
    QrCode {
        session: u64,
        unikey: String,
    },
    QrState {
        session: u64,
        code: i64,
    },
    LoginOk {
        session: u64,
        cookie: String,
    },
    LoginErr {
        session: u64,
        msg: String,
    },
}

#[derive(Clone)]
struct LoginUi {
    session: u64,
    unikey: String,
    tex: Option<egui::TextureHandle>,
    code: i64,
    message: String,
}

pub struct App {
    client: Client,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    account: Option<Account>,
    status: String,

    search_text: String,
    items: Vec<Track>,
    list_title: String,
    list_loading: bool,
    my_playlists: Vec<Playlist>,
    rec_playlists: Vec<Playlist>,
    selected_playlist: Option<i64>,

    player: player::Player,
    queue: Queue,
    loading: bool,
    trial: bool,
    list_req: u64,
    auth_req: u64,
    home_loading: bool,
    list_error: Option<String>,
    art: art::Art,
    view: Shell,
    tray: Option<std::rc::Rc<tray::Tray>>,
    tray_attempted: bool,
    exit_requested: bool,
    activation: Option<single_instance::WindowActivation>,
    current: Option<Track>,
    req: u64,
    play_epoch: Arc<AtomicU64>,
    lyrics: Option<Lyrics>,
    lyric_track_id: i64,
    volume: f32,

    dl_enabled: bool,
    dl_shown: bool,
    spatial: spatial::Desktop,

    login: Option<LoginUi>,
    login_session: u64,

    settings: Settings,
    demo: bool,
    demo_stage: u8,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_fonts(&cc.egui_ctx);
        apply_style(&cc.egui_ctx);
        #[cfg(debug_assertions)]
        let testing = std::env::args().any(|a| a == "--ui-test");
        #[cfg(not(debug_assertions))]
        let testing = false;
        let mut settings = if testing {
            Settings::default()
        } else {
            Settings::load()
        };
        settings.advance_ms = settings.advance_ms.clamp(-5000, 5000);
        let cookie = if testing { String::new() } else { read_cookie() };
        let client = Client::new(cookie);
        let (tx, rx) = channel();
        let activation = single_instance::WindowActivation::attach(cc, &cc.egui_ctx, tx.clone())
            .map_err(|e| log::warn!("single-instance window listener: {e}"))
            .ok();
        let mut app = App {
            client,
            tx,
            rx,
            account: None,
            status: String::new(),
            search_text: String::new(),
            items: Vec::new(),
            list_title: String::new(),
            list_loading: false,
            my_playlists: vec![],
            rec_playlists: vec![],
            selected_playlist: None,
            player: player::Player::new(),
            queue: Queue::default(),
            loading: false,
            trial: false,
            list_req: 0,
            auth_req: 0,
            home_loading: false,
            list_error: None,
            art: art::Art::new(&cc.egui_ctx),
            view: Shell::default(),
            tray: None,
            tray_attempted: false,
            exit_requested: false,
            activation,
            current: None,
            req: 0,
            play_epoch: Arc::new(AtomicU64::new(0)),
            lyrics: None,
            lyric_track_id: 0,
            volume: settings.volume.clamp(0.0, 1.0),
            dl_enabled: settings.desktop_lyrics,
            dl_shown: false,
            spatial: spatial::Desktop::default(),
            login: None,
            login_session: 0,
            settings,
            demo: std::env::args().any(|a| a == "--demo"),
            demo_stage: 0,
        };
        app.player.set_volume(app.volume);

        #[cfg(debug_assertions)]
        if std::env::args().any(|a| a == "--ui-test") {
            app.load_fixture();
            if std::env::args().any(|a| a == "--capture-ui") {
                app.check_controls();
            }
            return app;
        }
        app.bootstrap(&cc.egui_ctx);
        app
    }

    fn bootstrap(&mut self, ctx: &egui::Context) {
        self.refresh_account(ctx);
        self.load_rec_playlists(ctx);
    }

    fn load_rec_playlists(&mut self, ctx: &egui::Context) {
        self.home_loading = true;
        let client = self.client.clone();
        let tx = self.tx.clone();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::RecPlaylists(client.recommend_playlists()));
            ctx2.request_repaint();
        });
    }

    fn load_my_playlists(&mut self, ctx: &egui::Context) {
        let Some(acc) = self.account.clone() else { return };
        let req = self.auth_req;
        let client = self.client.clone();
        let tx = self.tx.clone();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            if let Ok(v) = client.user_playlists(acc.user_id) {
                let _ = tx.send(Msg::MyPlaylists(req, v));
            }
            ctx2.request_repaint();
        });
    }

    fn refresh_account(&mut self, ctx: &egui::Context) {
        self.auth_req += 1;
        let req = self.auth_req;
        let client = self.client.clone();
        let tx = self.tx.clone();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let acc = client.account();
            let _ = tx.send(Msg::Account(req, acc));
            ctx2.request_repaint();
        });
    }

    fn request_list(
        &mut self,
        title: String,
        playlist: Option<i64>,
        ctx: &egui::Context,
        fetch: impl FnOnce(&Client) -> Result<Vec<Track>, String> + Send + 'static,
    ) {
        self.list_req += 1;
        self.view.open_list();
        self.selected_playlist = playlist;
        self.list_title = title;
        self.list_loading = true;
        self.list_error = None;
        self.items.clear();
        let (client, tx, ctx, req) = (self.client.clone(), self.tx.clone(), ctx.clone(), self.list_req);
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Tracks {
                req,
                result: fetch(&client),
            });
            ctx.request_repaint();
        });
    }

    fn open_playlist(&mut self, p: &Playlist, ctx: &egui::Context) {
        let id = p.id;
        self.request_list(p.name.clone(), Some(id), ctx, move |c| c.playlist_tracks(id));
    }

    fn do_search(&mut self, ctx: &egui::Context) {
        let q = self.search_text.trim().to_owned();
        if !q.is_empty() {
            self.request_list(format!("搜索「{q}」"), None, ctx, move |c| c.search(&q));
        }
    }

    fn load_daily(&mut self, ctx: &egui::Context) {
        self.request_list("每日推荐".into(), None, ctx, Client::daily_songs);
    }

    fn play_from_list(&mut self, index: usize, ctx: &egui::Context) {
        if index >= self.items.len() {
            return;
        }
        self.queue.tracks.clone_from(&self.items);
        self.play_selected(index, ctx);
    }

    fn play_selected(&mut self, index: usize, ctx: &egui::Context) {
        if index >= self.queue.tracks.len() {
            return;
        }
        self.queue.select(index);
        self.start_track(index, ctx);
    }

    fn clear_audio(&mut self) {
        self.spatial.stop_preview();
        self.req += 1;
        self.play_epoch.store(self.req, Ordering::Release);
        self.player.stop();
        self.trial = false;
        self.loading = false;
        self.current = None;
        self.lyrics = None;
        self.lyric_track_id = 0;
        self.view.reset_lyrics();
        self.status.clear();
    }

    fn start_track(&mut self, index: usize, ctx: &egui::Context) {
        let Some(track) = self.queue.tracks.get(index).cloned() else {
            return;
        };
        // 先消费旧的完成状态，下一帧即使下载尚未结束也不能再次自动切歌。
        self.clear_audio();
        self.loading = true;
        self.current = Some(track.clone());
        let req = self.req;
        #[cfg(debug_assertions)]
        if track.id < 0 && std::env::args().any(|a| a == "--ui-test") {
            self.fixture_audio(&track);
            return;
        }
        self.status = format!("正在获取播放地址：{}", track.name);

        // 歌词
        {
            let client = self.client.clone();
            let tx = self.tx.clone();
            let ctx2 = ctx.clone();
            let id = track.id;
            std::thread::spawn(move || {
                let l = client.lyrics(id).map(|raw| lyrics::build(&raw));
                let _ = tx.send(Msg::Lyric {
                    req,
                    track_id: id,
                    lyrics: l,
                });
                ctx2.request_repaint();
            });
        }
        // 播放地址 + 音频文件：老请求切歌后停止重试/下载，界面区分两个阶段。
        let client = self.client.clone();
        let tx = self.tx.clone();
        let ctx2 = ctx.clone();
        let tr = track.clone();
        let epoch = self.play_epoch.clone();
        std::thread::spawn(move || {
            let started = Instant::now();
            let cancelled = || epoch.load(Ordering::Acquire) != req;
            let report = |stage: &str| {
                if !cancelled() {
                    let _ = tx.send(Msg::PlayProgress {
                        req,
                        status: format!("{}：{}", stage, tr.name),
                    });
                    ctx2.request_repaint();
                }
            };
            let result: Result<(PathBuf, bool), String> = (|| {
                let su = client.song_url_with_progress(&tr, &cancelled, |stage| report(stage))?;
                if cancelled() { return Err(playback_lookup::CANCELLED.into()); }
                let lookup_ms = started.elapsed().as_millis();
                let dir = std::env::temp_dir().join("dango-music-rust-cache");
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let kind = if su.trial { "trial" } else { "full" };
                let path = dir.join(format!("{}.{kind}.audio", tr.id));
                let ok = path.exists() && std::fs::metadata(&path).map(|m| m.len() > 0).unwrap_or(false);
                if ok {
                    report("正在读取缓存音频");
                } else {
                    report("地址已获取，正在加载音频");
                    let bytes = client.download_audio(&su.url, &cancelled)?;
                    if cancelled() { return Err(playback_lookup::CANCELLED.into()); }
                    let tmp = path.with_extension(format!("{}.{}.part", std::process::id(), req));
                    std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
                    if cancelled() {
                        let _ = std::fs::remove_file(&tmp);
                        return Err(playback_lookup::CANCELLED.into());
                    }
                    if let Err(e) = std::fs::rename(&tmp, &path) {
                        let _ = std::fs::remove_file(tmp);
                        if !path.exists() {
                            return Err(e.to_string());
                        }
                    }
                }
                log::info!("playback prepared: lookup_ms={lookup_ms} total_ms={} cache={ok}", started.elapsed().as_millis());
                Ok((path, su.trial))
            })();
            if cancelled() { return; }
            match result {
                Ok((path, trial)) => {
                    let _ = tx.send(Msg::PlayReady {
                        req,
                        track: tr,
                        path,
                        trial,
                    });
                }
                Err(msg) => {
                    log::info!("playback preparation failed: total_ms={}", started.elapsed().as_millis());
                    let _ = tx.send(Msg::PlayErr { req, msg });
                }
            }
            ctx2.request_repaint();
        });
    }

    fn next_track(&mut self, ctx: &egui::Context, auto: bool) {
        if let Some(i) = self.queue.advance(self.settings.mode, auto) {
            self.start_track(i, ctx);
        }
    }

    fn prev_track(&mut self, ctx: &egui::Context) {
        if let Some(i) = self.queue.previous(self.settings.mode) {
            self.start_track(i, ctx);
        }
    }

    fn toggle_play(&mut self, ctx: &egui::Context) {
        if self.loading {
            self.req += 1;
            self.play_epoch.store(self.req, Ordering::Release);
            self.loading = false;
            self.status = "已取消加载，点击播放重试".into();
            ctx.request_repaint();
            return;
        }
        if self.player.active() {
            self.player.toggle_pause();
        } else if !self.queue.tracks.is_empty() {
            self.start_track(self.queue.pos, ctx);
        } else if !self.items.is_empty() && self.view.page == Page::List {
            self.play_from_list(0, ctx);
        }
    }

    fn seek(&mut self, ms: u64) {
        if self.player.active() {
            let duration = self.duration();
            let target = if duration == 0 {
                ms
            } else {
                ms.min(duration.saturating_sub(1))
            };
            if let Err(e) = self.player.seek(target) {
                self.status = e;
            }
            self.view.follow();
        }
    }

    fn duration(&self) -> u64 {
        let metadata = self.current.as_ref().map_or(0, |t| t.duration_ms);
        if self.trial || metadata == 0 {
            self.player.duration().unwrap_or(metadata)
        } else {
            metadata
        }
    }

    fn toggle_desktop(&mut self) {
        self.spatial.stop_preview();
        self.dl_enabled = !self.dl_enabled;
        self.settings.desktop_lyrics = self.dl_enabled;
        self.settings.save();
    }

    fn logout(&mut self) {
        self.auth_req += 1;
        self.client.cookie.clear();
        save_cookie("");
        self.account = None;
        self.my_playlists.clear();
        self.status = "已退出登录".into();
    }

    // ------------------------------------------------------------ 扫码登录

    fn start_login(&mut self, ctx: &egui::Context) {
        self.login_session += 1;
        let session = self.login_session;
        self.login = Some(LoginUi {
            session,
            unikey: String::new(),
            tex: None,
            code: 0,
            message: "正在获取二维码…".to_string(),
        });
        let client = self.client.clone();
        let tx = self.tx.clone();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            match client.qr_key() {
                Err(e) => {
                    let _ = tx.send(Msg::LoginErr { session, msg: e });
                }
                Ok(unikey) => {
                    let _ = tx.send(Msg::QrCode {
                        session,
                        unikey: unikey.clone(),
                    });
                    ctx2.request_repaint();
                    loop {
                        std::thread::sleep(Duration::from_secs(2));
                        match client.qr_poll(&unikey) {
                            Ok((code, cookie)) => {
                                let _ = tx.send(Msg::QrState { session, code });
                                if code == 803 {
                                    if cookie.contains("MUSIC_U=") {
                                        let _ = tx.send(Msg::LoginOk { session, cookie });
                                    } else {
                                        let _ = tx.send(Msg::LoginErr {
                                            session,
                                            msg: "登录成功但没拿到 Cookie".to_string(),
                                        });
                                    }
                                    break;
                                }
                                if code == 800 {
                                    break;
                                }
                            }
                            Err(e) => {
                                let _ = tx.send(Msg::LoginErr { session, msg: e });
                                break;
                            }
                        }
                        ctx2.request_repaint();
                    }
                }
            }
            ctx2.request_repaint();
        });
    }

    // ------------------------------------------------------------ 消息

    fn handle_msg(&mut self, msg: Msg, ctx: &egui::Context) {
        match msg {
            Msg::OverlayFailed(err) => self.overlay_failed(err),
            Msg::Tray(action) => self.tray_action(action, ctx),
            Msg::Account(req, result) => {
                if req != self.auth_req {
                    return;
                }
                self.account = result.ok();
                self.load_my_playlists(ctx);
            }
            Msg::MyPlaylists(req, v) => {
                if req == self.auth_req {
                    self.my_playlists = v;
                }
            }
            Msg::RecPlaylists(result) => {
                self.home_loading = false;
                self.rec_playlists = result.unwrap_or_default();
            }
            Msg::Tracks { req, result } => {
                if self.list_req == req {
                    self.list_loading = false;
                    match result {
                        Ok(tracks) => self.items = tracks,
                        Err(e) => self.list_error = Some(e),
                    }
                }
            }
            Msg::PlayProgress { req, status } => {
                if req == self.req && self.loading {
                    self.status = status;
                }
            }
            Msg::PlayReady {
                req,
                track,
                path,
                trial,
            } => {
                if req != self.req {
                    return;
                }
                self.loading = false;
                self.trial = trial;
                self.status = if trial {
                    format!("试听：{}", track.name)
                } else {
                    String::new()
                };
                match self.player.play_file(&path, self.volume) {
                    Ok(()) => {}
                    Err(e) => {
                        self.status = format!("播放失败：{}", e);
                        log_line(&format!("play_file failed: {}", e));
                    }
                }
                self.current = Some(track);
            }
            Msg::PlayErr { req, msg } => {
                if req == self.req {
                    self.loading = false;
                    self.status = msg;
                }
            }
            Msg::Lyric {
                req,
                track_id,
                lyrics,
            } => {
                if req == self.req && self.current.as_ref().map(|t| t.id) == Some(track_id) {
                    self.lyrics = lyrics;
                    self.lyric_track_id = track_id;
                    self.view.follow();
                }
            }
            Msg::QrCode { session, unikey } => {
                if let Some(l) = self.login.as_mut() {
                    if l.session == session {
                        l.unikey = unikey.clone();
                        l.message = "用网易云音乐 App 扫码".to_string();
                        let url = format!("https://music.163.com/login?codekey={}", unikey);
                        if let Ok(code) = qrcode::QrCode::new(url.as_bytes()) {
                            let w = code.width();
                            let mut rgba = Vec::with_capacity(w * w * 4);
                            for c in code.to_colors() {
                                let v: u8 = match c {
                                    qrcode::Color::Dark => 0,
                                    qrcode::Color::Light => 255,
                                };
                                rgba.extend_from_slice(&[v, v, v, 255]);
                            }
                            let ci = egui::ColorImage::from_rgba_unmultiplied([w, w], &rgba);
                            l.tex = Some(ctx.load_texture("qr", ci, egui::TextureOptions::NEAREST));
                        }
                    }
                }
            }
            Msg::QrState { session, code } => {
                if let Some(l) = self.login.as_mut() {
                    if l.session == session {
                        l.code = code;
                        l.message = match code {
                            801 => "等待扫码".to_string(),
                            802 => "已扫码，请在手机上确认".to_string(),
                            803 => "登录成功".to_string(),
                            800 => "二维码已过期".to_string(),
                            other => format!("状态码 {}", other),
                        };
                    }
                }
            }
            Msg::LoginOk { session, cookie } => {
                if self.login.as_ref().map(|l| l.session) == Some(session) {
                    self.client.cookie = cookie.clone();
                    save_cookie(&cookie);
                    self.login = None;
                    self.status = "网易云登录成功".to_string();
                    self.refresh_account(ctx);
                }
            }
            Msg::LoginErr { session, msg } => {
                if let Some(l) = self.login.as_mut() {
                    if l.session == session {
                        l.message = msg;
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------- 样式

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for (name, path) in [("yahei", "C:\\Windows\\Fonts\\msyh.ttc")] {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert(name.to_owned(), egui::FontData::from_owned(bytes).into());
            for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts
                    .families
                    .entry(family)
                    .or_default()
                    .insert(0, name.to_owned());
            }
        }
    }
    for (name, file) in [("bold", "msyhbd.ttc"), ("icons", "segmdl2.ttf")] {
        if let Ok(bytes) = std::fs::read(format!("C:/Windows/Fonts/{file}")) {
            fonts
                .font_data
                .insert(name.into(), egui::FontData::from_owned(bytes).into());
        }
        let mut family = fonts.families[&egui::FontFamily::Proportional].clone();
        if fonts.font_data.contains_key(name) {
            family.insert(0, name.to_owned());
        }
        fonts.families.insert(egui::FontFamily::Name(name.into()), family);
    }
    ctx.set_fonts(fonts);
}

fn apply_style(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.visuals.dark_mode = true;
    style.visuals.panel_fill = BG;
    style.visuals.window_fill = PANEL;
    style.visuals.extreme_bg_color = egui::Color32::from_rgb(10, 15, 25);
    style.visuals.faint_bg_color = PANEL2;
    style.visuals.override_text_color = Some(TEXT);
    style.visuals.widgets.noninteractive.bg_fill = PANEL;
    style.visuals.widgets.noninteractive.fg_stroke.color = TEXT;
    style.visuals.widgets.inactive.bg_fill = PANEL2;
    style.visuals.widgets.inactive.weak_bg_fill = PANEL2;
    style.visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(40, 54, 82);
    style.visuals.widgets.active.bg_fill = egui::Color32::from_rgb(52, 68, 100);
    style.visuals.selection.bg_fill = ACCENT.linear_multiply(0.5);
    style.visuals.selection.stroke.color = ACCENT;
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    ctx.set_style(style);
}

// ---------------------------------------------------------------- App

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if !self.tray_attempted && ctx.cumulative_pass_nr() >= 2 {
            self.tray_attempted = true;
            if self.activation.is_none() {
                self.activation = single_instance::WindowActivation::attach(frame, ctx, self.tx.clone())
                    .map_err(|e| log::warn!("single-instance window listener retry: {e}"))
                    .ok();
            }
            self.tray = tray::Tray::new(frame, ctx, self.tx.clone());
        }
        let playing = self.player.active() && !self.player.is_paused();
        let delay = if playing && (self.view.page == Page::Lyrics || self.dl_shown) {
            25
        } else if playing {
            100
        } else {
            500
        };
        ctx.request_repaint_after(Duration::from_millis(delay));
        self.art.update(ctx);

        while let Ok(m) = self.rx.try_recv() {
            self.handle_msg(m, ctx);
        }
        self.handle_window_close(ctx);
        if self.player.active() {
            const WAIT: &str = "等待默认音频设备：";
            if let Some(issue) = self.player.output_issue() {
                self.status = format!("{WAIT}{issue}");
            } else if self.status.starts_with(WAIT) {
                self.status = if self.trial {
                    self.current.as_ref().map(|t| format!("试听：{}", t.name)).unwrap_or_default()
                } else {
                    String::new()
                };
            }
        }

        if self.demo {
            match self.demo_stage {
                0 => {
                    self.demo_stage = 1;
                    self.load_daily(ctx);
                }
                1 => {
                    if !self.list_loading && !self.items.is_empty() {
                        self.demo_stage = 2;
                        self.play_from_list(0, ctx);
                    }
                }
                _ => {}
            }
        }

        if self.player.finished() && !self.queue.tracks.is_empty() {
            self.next_track(ctx, true);
        }

        self.render(ctx);
        #[cfg(debug_assertions)]
        self.capture_fixture(ctx);
        if self.login.is_some() {
            self.ui_login_window(ctx);
        }
        self.update_desktop(ctx);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }
}

impl App {
    fn ui_login_window(&mut self, ctx: &egui::Context) {
        let Some(login) = self.login.clone() else { return };
        let mut close = false;
        let mut got_code = false;
        egui::Window::new("网易云扫码登录")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_min_width(260.0);
                if let Some(tex) = &login.tex {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(220.0, 220.0), egui::Sense::hover());
                    ui.painter().image(
                        tex.id(),
                        rect,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        egui::Color32::WHITE,
                    );
                } else {
                    ui.allocate_exact_size(egui::vec2(220.0, 220.0), egui::Sense::hover());
                }
                ui.add_space(6.0);
                ui.label(egui::RichText::new(&login.message).color(TEXT));
                if login.code == 800 {
                    if ui.button("重新获取").clicked() {
                        got_code = true;
                    }
                }
                if ui.button("关闭").clicked() {
                    close = true;
                }
            });
        if close {
            self.login = None;
        }
        if got_code {
            self.start_login(ctx);
        }
    }
}

#[allow(non_snake_case)]
#[link(name = "user32")]
extern "system" {
    fn FindWindowW(lpClassName: *const u16, lpWindowName: *const u16) -> isize;
    fn GetWindowLongPtrW(hwnd: isize, nIndex: i32) -> isize;
    fn SetWindowLongPtrW(hwnd: isize, nIndex: i32, dwNewLong: isize) -> isize;
    fn SetLayeredWindowAttributes(hwnd: isize, crKey: u32, bAlpha: u8, dwFlags: u32) -> i32;
    fn SetWindowPos(hwnd: isize, after: isize, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
}

/// 这台机器的 OpenGL 配置拿不到带 alpha 的 surface，eframe 的透明窗口用不了。
/// 退一步：桌面歌词窗口用纯黑底，再用 Win32 的 color-key（黑色 → 透明）把它变透明。
fn apply_lyrics_colorkey() -> bool {
    let title: Vec<u16> = "Dango Music 桌面歌词"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        let mut owner = 0;
        windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(hwnd as _, &mut owner);
        if hwnd == 0 || owner != std::process::id() {
            return false;
        }
        let ex = GetWindowLongPtrW(hwnd, -20); // GWL_EXSTYLE
        SetWindowLongPtrW(hwnd, -20, ex | 0x0008_0000); // WS_EX_LAYERED
        let success = SetLayeredWindowAttributes(hwnd, 0, 0, 1) != 0; // LWA_COLORKEY：纯黑透明
        SetWindowPos(hwnd, 0, 0, 0, 0, 0, 0x0002 | 0x0001 | 0x0004 | 0x0010 | 0x0020);
        success
    }
}

/// 命令行自检：不打开窗口，把网易云整条链路跑一遍，结果写到配置目录的 selftest.txt。
fn selftest() {
    use std::fmt::Write as _;
    let mut out = String::new();
    let _ = std::fs::write(std::env::temp_dir().join("dango-selftest-start.txt"), "start");
    let client = Client::new(read_cookie());
    let _ = writeln!(
        out,
        "cookie len={} has_music_u={}",
        client.cookie.len(),
        client.has_cookie()
    );
    let mut uid = 0i64;
    match client.account() {
        Ok(a) => {
            uid = a.user_id;
            let _ = writeln!(out, "account OK uid={} nickname={}", a.user_id, a.nickname);
        }
        Err(e) => {
            let _ = writeln!(out, "account ERR {}", e);
        }
    }
    if uid > 0 {
        match client.user_playlists(uid) {
            Ok(v) => {
                let _ = writeln!(out, "my_playlists {}", v.len());
                for p in v.iter().take(8) {
                    let _ = writeln!(out, "  {} | {} | {}", p.id, p.name, p.count);
                }
            }
            Err(e) => {
                let _ = writeln!(out, "my_playlists ERR {}", e);
            }
        }
    }
    match client.recommend_playlists() {
        Ok(v) => {
            let _ = writeln!(out, "recommend {}", v.len());
            for p in v.iter().take(3) {
                let _ = writeln!(out, "  {} | {} | {}", p.id, p.name, p.count);
            }
        }
        Err(e) => {
            let _ = writeln!(out, "recommend ERR {}", e);
        }
    }
    match client.qr_key() {
        Ok(k) => {
            let _ = writeln!(out, "qr_key OK len={}", k.len());
        }
        Err(e) => {
            let _ = writeln!(out, "qr_key ERR {}", e);
        }
    }
    match client.search("周杰伦") {
        Ok(v) => {
            let _ = writeln!(out, "search {}", v.len());
            for t in v.iter().take(3) {
                let _ = writeln!(out, "  {} | {} | {} | {}", t.id, t.name, t.artists, t.duration_ms);
            }
            if let Some(t) = v.first() {
                match client.lyrics(t.id) {
                    Some(raw) => {
                        let ly = lyrics::build(&raw);
                        let _ = writeln!(
                            out,
                            "lyrics lines={} first={:?}",
                            ly.lines.len(),
                            ly.lines.first().map(|l| l.text.clone()).unwrap_or_default()
                        );
                    }
                    None => {
                        let _ = writeln!(out, "lyrics none");
                    }
                }
                match client.song_url(t) {
                    Ok(su) => {
                        let _ = writeln!(
                            out,
                            "song_url trial={} url={}",
                            su.trial,
                            &su.url[..su.url.len().min(140)]
                        );
                        match client.download(&su.url) {
                            Ok(b) => {
                                let _ = writeln!(out, "download bytes={}", b.len());
                            }
                            Err(e) => {
                                let _ = writeln!(out, "download ERR {}", e);
                            }
                        }
                    }
                    Err(e) => {
                        let _ = writeln!(out, "song_url ERR {}", e);
                    }
                }
            }
        }
        Err(e) => {
            let _ = writeln!(out, "search ERR {}", e);
        }
    }
    let path = config_dir().join("selftest.txt");
    match std::fs::write(&path, &out) {
        Ok(_) => {
            let _ = writeln!(out, "config write ok: {}", path.display());
        }
        Err(e) => {
            let _ = writeln!(out, "config write ERR: {}", e);
        }
    }
    let _ = std::fs::write(std::env::temp_dir().join("dango-selftest.txt"), out);
}

fn main() -> eframe::Result {
    let _ = log::set_logger(&FILE_LOGGER);
    log::set_max_level(log::LevelFilter::Info);
    if std::env::args().any(|a| a == "--selftest") {
        selftest();
        return Ok(());
    }
    #[cfg(debug_assertions)]
    if std::env::args().any(|a| a == "--ui-test") {
        let root = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .join("../ui-check");
        std::fs::create_dir_all(&root).unwrap();
        std::env::set_var("DANGO_CONFIG_DIR", root);
    }
    #[cfg(debug_assertions)]
    if std::env::args().any(|a| a == "--export-3d") {
        std::fs::create_dir_all("target/ui-check").unwrap();
        spatial::preview::export();
        return Ok(());
    }
    let _single_instance = match single_instance::enter() {
        Ok(Some(guard)) => guard,
        Ok(None) => return Ok(()),
        Err(error) => {
            single_instance::report_error(&error);
            return Ok(());
        }
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Dango Music")
            .with_decorations(false)
            .with_icon(eframe::icon_data::from_png_bytes(art::LOGO).unwrap())
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([900.0, 560.0]),
        centered: true,
        ..Default::default()
    };
    eframe::run_native("Dango Music", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}
