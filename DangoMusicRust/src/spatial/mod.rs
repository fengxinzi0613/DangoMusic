//! 桌面歌词在独立窗口线程上按音频位置更新，不依赖主界面是否最小化。
mod layer;
#[cfg(debug_assertions)]
pub mod preview;
mod raster;
mod scene;
mod typeface;

use crate::{
    lyrics::{self, Lyrics},
    netease::RawLyrics,
    App, Msg,
};
use eframe::egui;
use std::{
    sync::{
        mpsc::{self, Receiver, Sender},
        Weak,
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::Foundation::POINT;

const PREVIEW: Duration = Duration::from_secs(9);

pub fn preview_lyrics() -> Lyrics {
    let mut yrc = String::new();
    for (start, step, s) in [
        (100, 155, "山城的风穿过轻轨"),
        (2300, 175, "江面亮起一盏盏灯"),
        (4700, 170, "夜色落在车窗上"),
    ] {
        yrc.push_str(&format!("[{start},2100]"));
        for (i, c) in s.chars().enumerate() {
            yrc.push_str(&format!("({},{step},0){c}", start + i * step));
        }
        yrc.push('\n');
    }
    lyrics::build(&RawLyrics{yrc:Some(yrc),tlyric:"[00:00.10]Wind slips through the monorail\n[00:02.30]Lights appear along the river\n[00:04.70]Night settles on the window".into(),..Default::default()})
}

enum Clock {
    Playback(Weak<rodio::Sink>),
    Preview(Instant),
}
impl Clock {
    fn time(&self) -> Option<u64> {
        match self {
            Self::Playback(h) => h
                .upgrade()
                .filter(|s| !s.empty())
                .map(|s| s.get_pos().as_millis() as u64),
            Self::Preview(start) => {
                let t = start.elapsed();
                (t < PREVIEW).then_some(t.as_millis() as u64)
            }
        }
    }
}
struct Song {
    lyrics: Lyrics,
    clock: Clock,
    translate: bool,
    advance: i32,
}
#[derive(PartialEq, Eq, Clone, Copy)]
struct Key {
    request: u64,
    translate: bool,
    advance: i32,
    preview: Option<Instant>,
}

struct Worker {
    tx: Sender<Option<Song>>,
    handle: Option<thread::JoinHandle<()>>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        // 关闭通道再等线程销毁窗口，确保没有残留的置顶歌词。
        let (placeholder, _) = mpsc::channel();
        drop(std::mem::replace(&mut self.tx, placeholder));
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[derive(Default)]
pub struct Desktop {
    worker: Option<Worker>,
    active: Option<Key>,
    preview: Option<Instant>,
}
impl Desktop {
    pub fn previewing(&self) -> bool {
        self.preview.is_some()
    }
    pub fn toggle_preview(&mut self) {
        self.preview = if self.preview.is_some() {
            None
        } else {
            Some(Instant::now())
        };
    }
    pub fn stop_preview(&mut self) {
        self.preview = None;
    }
    pub fn visible(&self) -> bool {
        self.active.is_some()
    }
}

impl App {
    pub(crate) fn update_desktop(&mut self, ctx: &egui::Context) {
        if self.spatial.preview.is_some_and(|t| t.elapsed() >= PREVIEW) {
            self.spatial.stop_preview();
        }
        let preview = self.spatial.preview;
        let enabled = self.dl_enabled
            && self.player.active()
            && self.lyrics.as_ref().is_some_and(|l| !l.lines.is_empty());
        let spatial = preview.is_some() || (enabled && self.settings.spatial);
        if enabled && !spatial {
            self.show_desktop_lyrics(ctx);
        } else if self.dl_shown {
            ctx.send_viewport_cmd_to(
                egui::ViewportId::from_hash_of("dango_desktop_lyrics"),
                egui::ViewportCommand::Close,
            );
            self.dl_shown = false;
        }
        if !spatial {
            if self.spatial.active.take().is_some() {
                if let Some(worker) = &self.spatial.worker {
                    let _ = worker.tx.send(None);
                }
            }
            if !self.dl_enabled || !self.settings.spatial {
                self.spatial.worker = None;
            }
            return;
        }
        let key = Key {
            request: self.req,
            translate: self.settings.translation,
            advance: self.settings.advance_ms,
            preview,
        };
        if self.spatial.active == Some(key) {
            return;
        }
        let (lyrics, clock, advance) = if let Some(start) = preview {
            (preview_lyrics(), Clock::Preview(start), 0)
        } else {
            let (Some(ly), Some(clock)) = (&self.lyrics, self.player.clock()) else {
                return;
            };
            (ly.clone(), Clock::Playback(clock), key.advance)
        };
        if self.spatial.worker.is_none() {
            let (tx, rx) = mpsc::channel();
            let result = self.tx.clone();
            let wake = ctx.clone();
            let thread = thread::Builder::new().name("Dango-3D".into()).spawn(move || {
                if let Err(e) = run(rx) {
                    let _ = result.send(Msg::OverlayFailed(e));
                    wake.request_repaint();
                }
            });
            match thread {
                Ok(handle) => {
                    self.spatial.worker = Some(Worker {
                        tx,
                        handle: Some(handle),
                    })
                }
                Err(e) => {
                    self.overlay_failed(e.to_string());
                    return;
                }
            }
        }
        let song = Song {
            lyrics,
            clock,
            advance,
            translate: key.translate,
        };
        if self.spatial.worker.as_ref().unwrap().tx.send(Some(song)).is_err() {
            self.overlay_failed("歌词线程已退出".into());
        } else {
            self.spatial.active = Some(key);
        }
    }

    pub(crate) fn overlay_failed(&mut self, err: String) {
        self.spatial = Desktop::default();
        self.settings.spatial = false;
        self.status = format!("3D 歌词不可用，已切回平面歌词 · {err}");
        crate::log_line(&self.status);
    }
}

fn run(rx: Receiver<Option<Song>>) -> Result<(), String> {
    let mut renderer = raster::Renderer::new()?;
    let mut layer = layer::Layer::new()?;
    let mut origin = POINT::default();
    let mut area = layer::monitor(origin).ok_or("无法读取显示器工作区")?;
    let mut focus = (0.5, 0.51);
    let mut pressed = true;
    let mut click: Option<Instant> = None;
    let mut song: Option<Song> = None;
    let mut last = None;
    let mut delay = Duration::ZERO;
    let mut monitor_check = Instant::now();
    #[cfg(debug_assertions)]
    let mut first = true;
    loop {
        match rx.recv_timeout(delay) {
            Ok(new) => {
                song = new;
                last = None;
                if let Some(s) = &song {
                    renderer.reset(&s.lyrics, focus);
                } else {
                    layer.hide();
                    click = None;
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        layer::pump();
        let begin = Instant::now();
        delay = Duration::from_millis(100);
        let Some(s) = &song else { continue };
        let Some(time) = s.clock.time() else {
            layer.hide();
            last = None;
            continue;
        };
        let ms = lyrics::adjusted(time, s.advance);
        if let Some(point) = layer::desktop_press(&mut pressed) {
            if let Some(work) = layer::monitor(point) {
                origin = point;
                area = work;
                focus = (
                    ((point.x - work.x) as f32 / work.w() as f32).clamp(0., 1.),
                    ((point.y - work.y) as f32 / work.h() as f32).clamp(0., 1.),
                );
                click = Some(begin);
                renderer.reset(&s.lyrics, focus);
            }
        }
        if monitor_check.elapsed() >= Duration::from_secs(1) {
            monitor_check = begin;
            if let Some(new) = layer::monitor(origin).filter(|b| *b != area) {
                area = new;
                last = None;
                renderer.reset(&s.lyrics, focus);
            }
        }
        let moved = click.map(|t| t.elapsed().as_secs_f32());
        let cut = layer::controls(area);
        let state = (ms, cut);
        if moved.is_none() && last == Some(state) {
            delay = Duration::from_millis(25);
            continue;
        }
        if moved.is_some_and(|t| t >= 0.92) {
            click = None;
        }
        last = Some(state);
        renderer.render(&s.lyrics, s.translate, ms, area.w(), area.h(), moved);
        if let Some(bounds) = cut {
            renderer.frame.exclude(bounds);
        }
        layer.present(area, &renderer.frame)?;
        #[cfg(debug_assertions)]
        if first && !renderer.frame.bounds.empty() {
            eprintln!(
                "3D 已提交到 Windows 分层窗口，透明穿透、置顶和不抢焦点检查通过，范围 {:?}",
                renderer.frame.bounds
            );
            first = false;
        }
        delay = Duration::from_micros(16667).saturating_sub(begin.elapsed());
    }
    Ok(())
}
