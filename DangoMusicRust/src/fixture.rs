//! 仅调试构建可用的本地界面检查，生成空白 PCM，不使用账号和曲库。
use super::*;
impl App {
    pub fn load_fixture(&mut self) {
        self.items = (1..=24)
            .map(|i| Track {
                id: -i,
                name: format!("同步检查 · 第 {i} 段"),
                artists: "Dango Music".into(),
                album: "本地静音测试".into(),
                duration_ms: 60000,
                ..Track::default()
            })
            .collect();
        self.list_title = "本地同步测试".into();
        self.queue.tracks = self.items.clone();
        self.current = Some(self.items[0].clone());
        self.fixture_audio(&self.items[0].clone());
        self.view.page = Page::Lyrics;
    }

    pub fn fixture_audio(&mut self, track: &Track) {
        let path = config_dir().join("silence.wav");
        let len = 16000u32 * 60;
        let mut bytes = b"RIFF".to_vec();
        bytes.extend((len + 36).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16u32.to_le_bytes());
        bytes.extend([1, 0, 1, 0]);
        bytes.extend(8000u32.to_le_bytes());
        bytes.extend(16000u32.to_le_bytes());
        bytes.extend([2, 0, 16, 0]);
        bytes.extend(b"data");
        bytes.extend(len.to_le_bytes());
        bytes.resize(len as usize + 44, 0);
        if !path.exists() {
            std::fs::write(&path, &bytes).unwrap();
        }
        let mut yrc = String::new();
        let mut tlyric = String::new();
        for i in 0..15 {
            let t = i * 4000;
            yrc.push_str(&format!(
                "[{t},4000]({t},2000,0)逐字显示({},2000,0)同步检查 {:02}\n",
                t + 2000,
                i + 1
            ));
            tlyric.push_str(&format!("[00:{:02}.00]Timeline test  {:02}\n", i * 4, i + 1));
        }
        self.lyrics = Some(lyrics::build(&netease::RawLyrics {
            yrc: Some(yrc),
            tlyric,
            ..Default::default()
        }));
        self.lyric_track_id = track.id;
        self.loading = false;
        if let Err(e) = self.player.play_file(&path, 0.) {
            self.status = e;
        } else {
            self.seek(17000);
            self.player.toggle_pause();
        }
    }
}

impl App {
    pub fn capture_fixture(&mut self, ctx: &egui::Context) {
        use egui::{Event, ViewportCommand as Cmd};
        if !std::env::args().any(|s| s == "--ui-test") || !std::env::args().any(|s| s == "--capture-ui") {
            return;
        }
        let dir = config_dir();
        let stage = self.demo_stage;
        let start = ctx.data_mut(|d| {
            *d.get_temp_mut_or_insert_with(egui::Id::new(("frame", stage)), std::time::Instant::now)
        });
        ctx.request_repaint_after(Duration::from_millis(50));
        let name = ["lyrics", "list", "queue", "mini", "restore", "home"];
        if let Some(img) = ctx.input(|i| {
            i.events.iter().find_map(|ev| match ev {
                Event::Screenshot {
                    image, viewport_id, ..
                } if *viewport_id == egui::ViewportId::ROOT => Some(image.clone()),
                _ => None,
            })
        }) {
            if stage as usize >= name.len() {
                return;
            }
            let file = name[stage as usize];
            let data: Vec<_> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
            image::save_buffer(
                dir.join(format!("{file}.png")),
                &data,
                img.width() as u32,
                img.height() as u32,
                image::ColorType::Rgba8,
            )
            .unwrap();
            eprintln!(
                "{file}: size={:?} pos={} paused={} tray={} desktop={}",
                img.size,
                self.player.position_ms(),
                self.player.is_paused(),
                self.tray.as_ref().is_some_and(|t| t.available()),
                self.dl_shown || self.spatial.visible()
            );
            self.demo_stage += 1;
            match stage {
                0 => {
                    self.view.page = Page::List;
                    self.seek(32000);
                    self.dl_enabled = false;
                    ctx.send_viewport_cmd(Cmd::InnerSize(egui::vec2(900., 560.)));
                }
                1 => {
                    self.view.page = Page::Queue;
                    self.dl_enabled = true;
                    self.next_track(ctx, false);
                }
                2 => {
                    self.toggle_mini(ctx);
                    self.toggle_play(ctx);
                }
                3 => {
                    self.toggle_mini(ctx);
                    self.view.page = Page::Lyrics;
                    self.seek(59800);
                }
                4 => {
                    assert_eq!(self.queue.pos, 2, "自然结束只应前进一首");
                    eprintln!("自然结束切歌检查通过");
                    self.clear_audio();
                    self.queue = Queue::default();
                    self.view.page = Page::Home;
                    if std::env::args().any(|s| s == "--check-tray") {
                        self.spatial.toggle_preview();
                        self.view.page = Page::Lyrics;
                        self.hide_to_tray(ctx);
                        if let Some(t) = &self.tray {
                            t.test_restore();
                        }
                    } else {
                        self.load_rec_playlists(ctx);
                    }
                    ctx.send_viewport_cmd(Cmd::InnerSize(egui::vec2(1180., 760.)));
                }
                _ => self.request_exit(ctx),
            }
        } else if start.elapsed().as_millis() > if stage == 5 { 5500 } else { 900 } {
            let key = egui::Id::new(("captured", stage));
            if !ctx.data(|d| d.get_temp::<bool>(key).unwrap_or_default()) {
                ctx.send_viewport_cmd(Cmd::Screenshot(Default::default()));
                ctx.data_mut(|d| d.insert_temp(key, true));
            }
        }
    }
}

// 通过独立的 egui 上下文回放指针事件，只对测试音频做跳转，不触碰系统鼠标。
impl App {
    pub fn check_controls(&mut self) {
        use egui::{Context, Event, PointerButton, Pos2, RawInput, Rect, Shape, Vec2};
        let ctx = Context::default();
        install_fonts(&ctx);
        apply_style(&ctx);
        let mut clock = 0.;
        let mut frame = |app: &mut App, events| {
            clock += 1. / 30.;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1180., 760.))),
                time: Some(clock),
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| app.render(ctx))
        };
        let mut click_text = |app: &mut App, text: &str| {
            for _ in 0..18 {
                frame(app, vec![]);
            }
            let out = frame(app, vec![]);
            let pos = out
                .shapes
                .iter()
                .find_map(|sh| match &sh.shape {
                    Shape::Text(t) if t.galley.job.text == text => Some(t.pos + t.galley.size() / 2.),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("控件不可见 {text}"));
            frame(app, vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                frame(
                    app,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                );
            }
        };
        if !self.player.active() {
            eprintln!("无音频设备，跳过音频交互测试");
            return;
        }
        assert_eq!(self.duration(), 60000);
        self.handle_msg(
            Msg::Lyric {
                req: self.req.wrapping_sub(1),
                track_id: -1,
                lyrics: None,
            },
            &ctx,
        );
        assert!(self.lyrics.is_some());
        click_text(self, "逐字显示同步检查 06");
        assert!(
            self.player.position_ms().abs_diff(20000) < 100,
            "点句跳转失败: {}",
            self.player.position_ms()
        );
        assert!(self.player.is_paused());
        click_text(self, "3D 浮动");
        assert!(!self.settings.spatial && !Settings::load().spatial);
        click_text(self, "平面歌词");
        assert!(self.settings.spatial && Settings::load().spatial);
        click_text(self, "预览 3D");
        assert!(self.spatial.previewing());
        click_text(self, "停止预览");
        assert!(!self.spatial.previewing());
        click_text(self, "翻译");
        assert!(!self.settings.translation);
        click_text(self, "翻译");
        assert!(self.settings.translation);
        click_text(self, "播放队列");
        assert!(self.view.page == Page::Queue);
        click_text(self, "桌面歌词");
        assert!(!self.dl_enabled);
        assert!(!Settings::load().desktop_lyrics);
        click_text(self, "桌面歌词");
        assert!(self.dl_enabled);
        assert!(Settings::load().desktop_lyrics);
        click_text(self, "同步检查 · 第 3 段");
        assert_eq!(self.queue.pos, 2);
        self.list_req = 7;
        self.list_loading = true;
        self.handle_msg(
            Msg::Tracks {
                req: 6,
                result: Ok(vec![]),
            },
            &ctx,
        );
        assert!(self.list_loading && self.items.len() == 24);
        self.handle_msg(
            Msg::Tracks {
                req: 7,
                result: Err("测试".into()),
            },
            &ctx,
        );
        assert!(!self.list_loading && self.list_error.is_some());
        self.list_error = None;
        self.play_selected(0, &ctx);
        self.view.page = Page::Lyrics;
        eprintln!("点句跳转、保持暂停、翻译、桌面开关持久化、队列切歌、异步列表竞态检查通过");
    }
}
