use crate::{fmt_ms, lyrics, queue::Mode, tray::Action, App, ACCENT, DIM, TEXT};
use eframe::egui::{self, ViewportCommand as Cmd, *};
mod library;
mod sing;

#[derive(Default, Clone, Copy, PartialEq)]
pub enum Page {
    #[default]
    Home,
    List,
    Lyrics,
    Queue,
}

#[derive(Default)]
pub struct Shell {
    pub page: Page,
    last: Page,
    filter: String,
    filtered: Option<((u64, bool, usize), String, std::sync::Arc<[usize]>)>,
    locate: bool,
    seek_preview: Option<u64>,
    manual_until: f64,
    lyric_index: Option<usize>,
    mini: Option<(Vec2, Pos2, bool)>,
    last_volume: f32,
    focus_search: bool,
    confirm_clear: bool,
    library: Page,
}

impl Shell {
    pub fn open_list(&mut self) {
        self.filter.clear();
        self.go(Page::List);
    }
    fn go(&mut self, page: Page) {
        if page != self.page {
            if matches!(self.page, Page::Home | Page::List) {
                self.library = self.page;
            }
            self.last = if matches!(page, Page::Queue | Page::Lyrics) {
                self.library
            } else {
                self.page
            };
            self.page = page;
            self.confirm_clear = false;
            self.locate = page == Page::Queue;
            self.follow();
        }
    }
    pub fn follow(&mut self) {
        self.manual_until = 0.0;
        self.lyric_index = None;
    }
    pub fn reset_lyrics(&mut self) {
        self.seek_preview = None;
        self.follow();
    }
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w.max(1.), h.max(1.)))
}
fn centered(center: Pos2, size: f32) -> Rect {
    Rect::from_center_size(center, Vec2::splat(size))
}
fn white(alpha: u8) -> Color32 {
    Color32::from_rgba_premultiplied(alpha, alpha, alpha, alpha)
}
fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
fn icon(ui: &Ui, pos: Pos2, glyph: char, size: f32, color: Color32) {
    ui.painter().text(
        pos,
        Align2::CENTER_CENTER,
        glyph,
        FontId::new(size, FontFamily::Name("icons".into())),
        color,
    );
}
fn label(ui: &Ui, r: Rect, text: &str, size: f32, color: Color32, strong: bool) {
    let font = if strong {
        bold(size)
    } else {
        FontId::proportional(size)
    };
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap.max_rows = 1;
    job.wrap.max_width = r.width();
    job.wrap.break_anywhere = true;
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(
        pos2(r.left(), r.center().y - galley.size().y * 0.5),
        galley,
        color,
    );
}
fn middle(ui: &Ui, p: Pos2, text: &str, size: f32, color: Color32) {
    ui.painter()
        .text(p, Align2::CENTER_CENTER, text, FontId::proportional(size), color);
}
fn glass(ui: &Ui, r: Rect, radius: u8, alpha: u8) {
    ui.painter().rect(
        r,
        radius,
        white(alpha),
        Stroke::new(1_f32, white(alpha.saturating_add(16))),
        StrokeKind::Inside,
    );
}
fn hit(ui: &Ui, r: Rect, key: impl std::hash::Hash) -> Response {
    ui.interact(r, ui.id().with(key), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
}
fn button(ui: &Ui, r: Rect, key: &str, glyph: char, tip: &str, active: bool) -> bool {
    let resp = hit(ui, r, key);
    let t = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
    if t > 0.0 {
        ui.painter().rect_filled(r, 12, white((t * 24.) as u8));
    }
    icon(
        ui,
        r.center(),
        glyph,
        if resp.is_pointer_button_down_on() {
            14.
        } else {
            16.
        },
        if active { ACCENT } else { TEXT },
    );
    resp.on_hover_text(tip).clicked()
}
fn pill(ui: &Ui, r: Rect, name: &str, active: bool) -> bool {
    let resp = hit(ui, r, name);
    if active {
        ui.painter().rect_filled(r, 18, ACCENT);
    } else {
        glass(ui, r, 18, if resp.hovered() { 31 } else { 13 });
    }
    middle(
        ui,
        r.center(),
        name,
        13.,
        if active { Color32::WHITE } else { TEXT },
    );
    resp.clicked()
}
fn child(ui: &mut Ui, r: Rect, name: &str) -> Ui {
    let mut u = ui.new_child(
        UiBuilder::new()
            .id_salt(name)
            .max_rect(r)
            .layout(Layout::top_down(Align::Min)),
    );
    u.set_clip_rect(ui.clip_rect().intersect(r));
    u
}

// 柔和色斑用一个低密度网格绘制，无须截取桌面或做实时模糊。
fn background(ui: &Ui, r: Rect) {
    let mut mesh = Mesh::default();
    let n = 30u32;
    for y in 0..=n {
        for x in 0..=n {
            let (u, v) = (x as f32 / n as f32, y as f32 / n as f32);
            let glow = |a: f32, b: f32, k: f32| (-((u - a).powi(2) * 1.5 + (v - b).powi(2)) * k).exp();
            let rose = glow(0.055, 0.1, 32.);
            let teal = glow(0.18, 1.05, 6.);
            let blue = glow(0.87, 0.26, 8.);
            let violet = glow(0.83, 1.07, 21.);
            let color = Color32::from_rgb(
                (14. + 61. * rose + 13. * blue + 27. * violet) as u8,
                (17. + 14. * rose + 31. * teal + 13. * blue + 17. * violet) as u8,
                (30. + 23. * rose + 19. * teal + 34. * blue + 39. * violet) as u8,
            );
            let i = mesh.vertices.len() as u32;
            mesh.colored_vertex(r.min + vec2(r.width() * u, r.height() * v), color);
            if x > 0 && y > 0 {
                mesh.add_triangle(i - n - 2, i - n - 1, i);
                mesh.add_triangle(i - n - 2, i, i - 1);
            }
        }
    }
    ui.painter().add(mesh);
}

fn slider(ui: &Ui, r: Rect, key: &str, fraction: f32) -> (f32, Response) {
    let resp = ui
        .interact(r, ui.id().with(key), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::PointingHand);
    let f = resp
        .interact_pointer_pos()
        .map_or(fraction, |p| (p.x - r.left()) / r.width())
        .clamp(0., 1.);
    let line = Rect::from_center_size(r.center(), vec2(r.width(), 4.));
    ui.painter().rect_filled(line, 3, white(40));
    let x = r.left() + f * r.width();
    if f > 0. {
        ui.painter()
            .rect_filled(Rect::from_min_max(line.min, pos2(x, line.bottom())), 3, ACCENT);
    }
    if resp.hovered() || resp.dragged() || key == "volume" {
        ui.painter()
            .circle_filled(pos2(x, r.center().y), 5., Color32::WHITE);
    }
    (f, resp)
}

impl App {
    fn cover(&mut self, ui: &Ui, r: Rect, url: &str, seed: i64, radius: u8) {
        let size = if r.width() > 220. {
            640
        } else if r.width() > 64. {
            320
        } else {
            96
        };
        if let Some(id) = self.art.get(url, size) {
            Image::new((id, r.size())).corner_radius(radius).paint_at(ui, r);
        } else {
            let colors = [
                (60, 49, 84),
                (51, 67, 103),
                (75, 46, 75),
                (40, 76, 82),
                (88, 63, 77),
                (43, 65, 90),
            ];
            let (a, b, c) = colors[seed.unsigned_abs() as usize % colors.len()];
            ui.painter().rect_filled(r, radius, Color32::from_rgb(a, b, c));
            let w = r.width();
            for fraction in [0.19, 0.26, 0.31, 0.36] {
                ui.painter().circle_stroke(
                    r.center(),
                    w * fraction,
                    Stroke::new((w / 90.).max(0.7), white(30)),
                );
            }
            ui.painter().circle_filled(r.center(), w * 0.14, white(32));
            ui.painter()
                .circle_filled(r.center(), (w * 0.036).max(1.5), white(160));
        }
        ui.painter()
            .rect_stroke(r, radius, Stroke::new(1_f32, white(24)), StrokeKind::Inside);
    }

    pub fn render(&mut self, ctx: &Context) {
        self.shortcuts(ctx);
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            let r = ui.max_rect();
            background(ui, r);
            if self.view.mini.is_some() {
                self.mini(ui, r);
                return;
            }
            self.title(ui, r);
            let edge = if r.width() < 1040. { 195. } else { 224. };
            let side = rect(14., 48., edge, r.height() - 62.);
            let main = rect(side.right() + 14., 48., r.width() - edge - 42., r.height() - 62.);
            let bar = rect(main.left(), main.bottom() - 92., main.width(), 92.);
            let content = rect(
                main.left() + 9.,
                main.top(),
                main.width() - 18.,
                main.height() - 103.,
            );
            glass(ui, side, 21, 12);
            self.sidebar(ui, side);
            match self.view.page {
                Page::Home => self.home(ui, content),
                Page::List | Page::Queue => self.list(ui, content),
                Page::Lyrics => self.sing(ui, content),
            }
            glass(ui, bar, 20, 13);
            self.player_bar(ui, bar);
            if !self.status.is_empty() {
                let msg = rect(main.center().x - 206., bar.top() - 43., 412., 34.);
                ui.painter().rect_filled(msg, 16, Color32::from_rgb(54, 45, 68));
                label(
                    ui,
                    rect(msg.left() + 18., msg.top(), msg.width() - 55., 34.),
                    &self.status,
                    13.,
                    TEXT,
                    false,
                );
                icon(ui, msg.right_center() - vec2(18., 0.), '\u{e711}', 12., DIM);
                if hit(ui, msg, "notice").on_hover_text(&self.status).clicked() {
                    self.status.clear();
                }
            }
            resize_edges(ui, r);
        });
    }

    fn title(&mut self, ui: &Ui, r: Rect) {
        let title = rect(14., 7., r.width() - 28., 34.);
        glass(ui, title, 17, 10);
        let ctx = ui.ctx();
        let drag = ui.interact(
            rect(20., 7., r.width() - 232., 34.),
            ui.id().with("drag"),
            Sense::click_and_drag(),
        );
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if drag.double_clicked() {
            ctx.send_viewport_cmd(Cmd::Maximized(!maximized));
        } else if drag.drag_started() {
            ctx.send_viewport_cmd(Cmd::StartDrag);
        }
        let c = title.center();
        Image::new((self.art.logo.id(), Vec2::splat(23.))).paint_at(ui, centered(c - vec2(54., 0.), 23.));
        label(
            ui,
            rect(c.x - 36., title.top(), 100., 34.),
            "Dango Music",
            14.,
            TEXT,
            true,
        );
        let slot = |n: f32| centered(title.right_center() - vec2(22. + n * 36., 0.), 30.);
        if button(
            ui,
            slot(if self.tray.is_some() { 4. } else { 3. }),
            "mini",
            '\u{ee49}',
            "迷你播放器",
            false,
        ) {
            self.toggle_mini(ctx);
        }
        if self.tray.is_some() && button(ui, slot(3.), "tray", '\u{e74b}', "收进系统托盘", false) {
            self.hide_to_tray(ctx);
        }
        if button(ui, slot(2.), "min", '\u{e921}', "最小化", false) {
            ctx.send_viewport_cmd(Cmd::Minimized(true));
        }
        if button(
            ui,
            slot(1.),
            "max",
            if maximized { '\u{e923}' } else { '\u{e922}' },
            "最大化 / 还原",
            false,
        ) {
            ctx.send_viewport_cmd(Cmd::Maximized(!maximized));
        }
        let close_tip = if self.tray.is_some() {
            "关闭到托盘并继续播放（托盘不可用时退出）"
        } else {
            "退出播放器（托盘不可用）"
        };
        if button(ui, slot(0.), "close", '\u{e8bb}', close_tip, false) {
            self.close_or_hide(ctx);
        }
    }

    fn controls(&mut self, ui: &Ui, p: Pos2, mini: bool) {
        let ctx = ui.ctx();
        let dx = if mini { 42. } else { 54. };
        let slot = |n: f32| centered(p + vec2(n * dx, 0.), if mini { 32. } else { 37. });
        if button(ui, slot(-1.), "prev", '\u{e892}', "上一首  Ctrl + ←", false) {
            self.prev_track(ctx);
        }
        let playing = self.player.active() && !self.player.is_paused();
        let play_tip = if self.loading { "取消加载  空格" } else { "播放 / 暂停  空格" };
        let play =
            hit(ui, centered(p, if mini { 36. } else { 41. }), "play").on_hover_text(play_tip);
        if self.loading {
            Spinner::new()
                .size(21.)
                .color(ACCENT)
                .paint_at(ui, centered(p, 22.));
            if play.clicked() {
                self.toggle_play(ctx);
            }
        } else {
            ui.painter().circle_filled(
                p,
                play.rect.width() * 0.5,
                if play.hovered() {
                    Color32::from_rgb(255, 98, 139)
                } else {
                    ACCENT
                },
            );
            icon(
                ui,
                p,
                if playing { '\u{e769}' } else { '\u{e768}' },
                17.,
                Color32::WHITE,
            );
            if play.clicked() {
                self.toggle_play(ctx);
            }
        }
        if button(ui, slot(1.), "next", '\u{e893}', "下一首  Ctrl + →", false) {
            self.next_track(ctx, false);
        }
        if mini {
            return;
        }
        let mode = self.settings.mode;
        let symbol = match mode {
            Mode::Loop => '\u{e8ee}',
            Mode::One => '\u{e8ed}',
            Mode::Shuffle => '\u{e8b1}',
        };
        if button(ui, slot(-2.), "mode", symbol, mode.label(), mode != Mode::Loop) {
            self.settings.mode = mode.cycle();
            self.queue.reset_order();
            self.settings.save();
        }
        if button(
            ui,
            slot(2.),
            "queue",
            '\u{e142}',
            "播放队列",
            self.view.page == Page::Queue,
        ) {
            self.view.go(if self.view.page == Page::Queue {
                self.view.last
            } else {
                Page::Queue
            });
        }
    }

    fn player_bar(&mut self, ui: &Ui, r: Rect) {
        let c = pos2(r.center().x, r.top() + 34.);
        let art = centered(pos2(r.left() + 43., c.y), 48.);
        let info = rect(art.right() + 11., art.top(), c.x - 146. - art.right(), 48.);
        if let Some(t) = self.current.clone() {
            self.cover(ui, art, &t.cover, t.id, 11);
            label(
                ui,
                rect(info.left(), info.top(), info.width(), 24.),
                &t.name,
                15.,
                TEXT,
                true,
            );
            label(
                ui,
                rect(info.left(), info.top() + 24., info.width(), 22.),
                &t.artists,
                12.5,
                DIM,
                false,
            );
            if hit(ui, art.union(info), "show")
                .on_hover_text("打开歌词")
                .clicked()
            {
                self.view.go(Page::Lyrics);
            }
        } else {
            self.cover(ui, art, "", 1, 11);
            label(ui, info, "暂无播放", 14., DIM, false);
        }
        self.controls(ui, c, false);
        let vol_width = (r.width() * 0.12).clamp(68., 106.);
        let vol = rect(r.right() - vol_width - 24., c.y - 12., vol_width, 24.);
        if button(
            ui,
            centered(vol.left_center() - vec2(21., 0.), 32.),
            "mute",
            if self.volume == 0. { '\u{e74f}' } else { '\u{e767}' },
            "静音 / 恢复",
            false,
        ) {
            if self.volume > 0. {
                self.view.last_volume = self.volume;
                self.volume = 0.;
            } else {
                self.volume = if self.view.last_volume > 0. {
                    self.view.last_volume
                } else {
                    0.5
                };
            }
            self.save_volume();
        }
        let (v, resp) = slider(ui, vol, "volume", self.volume);
        if resp.clicked() || resp.dragged() {
            self.volume = v;
            self.player.set_volume(v);
        }
        if resp.drag_stopped() || resp.clicked() {
            self.save_volume();
        }
        resp.on_hover_text(format!("{:.0}%", self.volume * 100.));
        let lyric = centered(vol.left_center() - vec2(63., 0.), 32.);
        if pill(ui, lyric, "词", self.view.page == Page::Lyrics) {
            self.view.go(if self.view.page == Page::Lyrics {
                self.view.last
            } else {
                Page::Lyrics
            });
        }
        let time = r.bottom() - 19.;
        let progress = rect(r.left() + 71., time - 11., r.width() - 142., 22.);
        let dur = self.duration();
        let pos = self
            .view
            .seek_preview
            .unwrap_or_else(|| self.player.position_ms());
        let (f, response) = slider(ui, progress, "seek", pos as f32 / dur.max(1) as f32);
        if self.player.active() && dur > 0 {
            let ms = (dur as f32 * f) as u64;
            if response.dragged() {
                self.view.seek_preview = Some(ms);
            }
            if response.drag_stopped() || response.clicked() {
                let target = self.view.seek_preview.take().unwrap_or(ms);
                self.seek(target);
            }
        }
        middle(ui, pos2(r.left() + 40., time), &fmt_ms(pos), 12., DIM);
        middle(ui, pos2(r.right() - 40., time), &fmt_ms(dur), 12., DIM);
    }
    fn save_volume(&mut self) {
        self.player.set_volume(self.volume);
        self.settings.volume = self.volume;
        self.settings.save();
    }

    pub fn tray_action(&mut self, action: Action, ctx: &Context) {
        match action {
            Action::Show => {
                if self.view.mini.is_some() {
                    self.toggle_mini(ctx);
                }
                ctx.send_viewport_cmd(Cmd::Visible(true));
                ctx.send_viewport_cmd(Cmd::Minimized(false));
                ctx.send_viewport_cmd(Cmd::Focus);
            }
            Action::Toggle => self.toggle_play(ctx),
            Action::Previous => self.prev_track(ctx),
            Action::Next => self.next_track(ctx, false),
            Action::Desktop => self.toggle_desktop(),
            Action::Exit => self.request_exit(ctx),
        }
    }

    fn tray_available(&self) -> bool {
        self.tray.as_ref().is_some_and(|tray| tray.available())
    }

    pub(crate) fn hide_to_tray(&mut self, ctx: &Context) {
        if self.tray_available() {
            ctx.send_viewport_cmd(Cmd::Visible(false));
        } else {
            // The dedicated tray button must never leave the player inaccessible.
            self.status = "托盘不可用，已保留主窗口".into();
        }
    }

    fn close_or_hide(&mut self, ctx: &Context) {
        if self.tray_available() {
            ctx.send_viewport_cmd(Cmd::Visible(false));
        } else {
            // A visible close button still provides a clear way to exit if tray
            // registration failed; do not create an unreachable background player.
            self.request_exit(ctx);
        }
    }

    pub(crate) fn request_exit(&mut self, ctx: &Context) {
        self.exit_requested = true;
        ctx.send_viewport_cmd(Cmd::Close);
    }

    pub(crate) fn handle_window_close(&mut self, ctx: &Context) {
        // System Close (Alt+F4, taskbar close, etc.) is distinct from the
        // explicit Exit action. Without a functioning tray, allow actual close.
        if !self.exit_requested
            && ctx.input(|i| i.viewport().close_requested())
            && self.tray_available()
        {
            ctx.send_viewport_cmd(Cmd::CancelClose);
            ctx.send_viewport_cmd(Cmd::Visible(false));
        }
    }

    pub(crate) fn toggle_mini(&mut self, ctx: &Context) {
        if let Some((size, pos, maximized)) = self.view.mini.take() {
            ctx.send_viewport_cmd(Cmd::WindowLevel(WindowLevel::Normal));
            ctx.send_viewport_cmd(Cmd::Resizable(true));
            ctx.send_viewport_cmd(Cmd::MinInnerSize(vec2(900., 560.)));
            ctx.send_viewport_cmd(Cmd::InnerSize(size));
            ctx.send_viewport_cmd(Cmd::OuterPosition(pos));
            if maximized {
                ctx.send_viewport_cmd(Cmd::Maximized(true));
            }
        } else {
            let (pos, max) = ctx.input(|i| {
                (
                    i.viewport().outer_rect.unwrap_or(i.screen_rect()).min,
                    i.viewport().maximized.unwrap_or(false),
                )
            });
            self.view.mini = Some((ctx.screen_rect().size(), pos, max));
            ctx.send_viewport_cmd(Cmd::Maximized(false));
            ctx.send_viewport_cmd(Cmd::MinInnerSize(vec2(380., 82.)));
            ctx.send_viewport_cmd(Cmd::InnerSize(vec2(428., 84.)));
            ctx.send_viewport_cmd(Cmd::Resizable(false));
            ctx.send_viewport_cmd(Cmd::WindowLevel(WindowLevel::AlwaysOnTop));
        }
    }

    fn mini(&mut self, ui: &Ui, r: Rect) {
        let ctx = ui.ctx();
        let cover = centered(pos2(40., r.center().y), 56.);
        let drag = ui.interact(
            rect(0., 0., r.width() - 178., r.height()),
            ui.id().with("mini_drag"),
            Sense::click_and_drag(),
        );
        if drag.drag_started() {
            ctx.send_viewport_cmd(Cmd::StartDrag);
        }
        if drag.double_clicked() {
            self.toggle_mini(ctx);
        }
        let track = self.current.clone().unwrap_or_default();
        self.cover(ui, cover, &track.cover, track.id, 12);
        label(
            ui,
            rect(80., r.center().y - 26., r.width() - 251., 26.),
            if track.name.is_empty() {
                "Dango Music"
            } else {
                &track.name
            },
            15.,
            TEXT,
            true,
        );
        let line = self.lyrics.as_ref().and_then(|ly| ly.current(self.lyric_time()));
        label(
            ui,
            rect(80., r.center().y + 1., r.width() - 251., 24.),
            line.map_or(&track.artists, |l| &l.text),
            12.5,
            DIM,
            false,
        );
        self.controls(ui, r.right_center() - vec2(104., 0.), true);
        if button(
            ui,
            centered(r.right_center() - vec2(21., 0.), 30.),
            "restore",
            '\u{e73f}',
            "回到主窗口  Esc",
            false,
        ) {
            self.toggle_mini(ctx);
        }
        let f = (self.player.position_ms() as f32 / self.duration().max(1) as f32).min(1.);
        ui.painter()
            .rect_filled(rect(0., r.bottom() - 3., r.width() * f, 3.), 0, ACCENT);
    }

    fn shortcuts(&mut self, ctx: &Context) {
        if self.login.is_some() {
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.login = None;
            }
            return;
        }
        if ctx.wants_keyboard_input() {
            return;
        }
        let key = |k| ctx.input(|i| i.key_pressed(k));
        if key(Key::Escape) {
            if self.view.mini.is_some() {
                self.toggle_mini(ctx);
            } else if matches!(self.view.page, Page::Queue | Page::Lyrics) {
                self.view.go(self.view.last);
            }
        }
        if key(Key::Space) {
            self.toggle_play(ctx);
        }
        if ctx.input(|i| i.modifiers.ctrl) {
            if key(Key::ArrowRight) {
                self.next_track(ctx, false);
            }
            if key(Key::ArrowLeft) {
                self.prev_track(ctx);
            }
            if key(Key::F) {
                self.view.focus_search = true;
            }
        } else {
            if key(Key::ArrowRight) {
                self.seek(self.player.position_ms().saturating_add(5000));
            }
            if key(Key::ArrowLeft) {
                self.seek(self.player.position_ms().saturating_sub(5000));
            }
            if key(Key::ArrowUp) || key(Key::ArrowDown) {
                self.volume = (self.volume + if key(Key::ArrowUp) { 0.05 } else { -0.05 }).clamp(0., 1.);
                self.save_volume();
            }
        }
    }
}

fn resize_edges(ui: &Ui, r: Rect) {
    use egui::viewport::ResizeDirection::*;
    if ui.input(|i| i.viewport().maximized.unwrap_or(false)) {
        return;
    }
    let Some(p) = ui.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let (l, t, b, rt) = (p.x < 6., p.y < 6., p.y > r.bottom() - 6., p.x > r.right() - 6.);
    let (dir, cursor) = match (l, rt, t, b) {
        (true, _, true, _) => (NorthWest, CursorIcon::ResizeNwSe),
        (true, _, _, true) => (SouthWest, CursorIcon::ResizeNeSw),
        (_, true, true, _) => (NorthEast, CursorIcon::ResizeNeSw),
        (_, true, _, true) => (SouthEast, CursorIcon::ResizeNwSe),
        (true, _, _, _) => (West, CursorIcon::ResizeHorizontal),
        (_, true, _, _) => (East, CursorIcon::ResizeHorizontal),
        (_, _, true, _) => (North, CursorIcon::ResizeVertical),
        (_, _, _, true) => (South, CursorIcon::ResizeVertical),
        _ => return,
    };
    ui.ctx().set_cursor_icon(cursor);
    if ui.input(|i| i.pointer.primary_pressed()) {
        ui.ctx().send_viewport_cmd(Cmd::BeginResize(dir));
    }
}
