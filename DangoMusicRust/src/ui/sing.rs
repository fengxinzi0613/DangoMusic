use super::*;
use crate::lyrics::Line;
use std::sync::Arc;

fn draw_words(painter: &Painter, origin: Pos2, galley: Arc<Galley>, line: &Line, time: u64, desktop: bool) {
    if desktop {
        for d in [
            vec2(-1., 0.),
            vec2(1., 0.),
            vec2(0., -1.),
            vec2(0., 1.),
            vec2(0., 2.),
        ] {
            painter.galley_with_override_text_color(
                origin + d,
                galley.clone(),
                Color32::from_rgb(29, 20, 45),
            );
        }
    }
    if line.words.is_empty() {
        painter.galley_with_override_text_color(origin, galley, Color32::WHITE);
        return;
    }
    let mut progress = line.sung_chars(time);
    painter.galley_with_override_text_color(
        origin,
        galley.clone(),
        if desktop {
            Color32::from_rgb(225, 222, 247)
        } else {
            Color32::from_rgb(179, 175, 202)
        },
    );
    for row in &galley.rows {
        if progress <= 0. {
            break;
        }
        let len = row.char_count_excluding_newline();
        let i = (progress.floor() as usize).min(len);
        let edge = if i == len {
            row.rect.right() + 3.
        } else {
            egui::lerp(row.x_offset(i)..=row.x_offset(i + 1), progress.fract())
        };
        let clip = Rect::from_min_max(
            origin + vec2(row.rect.left() - 2., row.rect.top()),
            origin + vec2(edge, row.rect.bottom()),
        );
        painter.with_clip_rect(clip).galley_with_override_text_color(
            origin,
            galley.clone(),
            if desktop {
                Color32::from_rgb(255, 133, 176)
            } else {
                ACCENT
            },
        );
        progress -= row.char_count_including_newline() as f32;
    }
}

fn fit(painter: &Painter, text: &str, size: f32, width: f32, strong: bool) -> Arc<Galley> {
    let layout = |s: f32| {
        painter.layout_no_wrap(
            text.to_owned(),
            if strong { bold(s) } else { FontId::proportional(s) },
            TEXT,
        )
    };
    let full = layout(size);
    if full.size().x <= width {
        return full;
    }
    let s = (size * width / full.size().x).floor().max(13.);
    if s > 13. {
        return layout(s);
    }
    let mut job = egui::text::LayoutJob::simple(text.into(), FontId::proportional(s), TEXT, width);
    job.wrap.max_rows = if strong { 3 } else { 2 };
    job.wrap.break_anywhere = true;
    painter.layout_job(job)
}

impl App {
    pub(super) fn lyric_time(&self) -> u64 {
        lyrics::adjusted(self.player.position_ms(), self.settings.advance_ms)
    }

    pub(super) fn sing(&mut self, ui: &mut Ui, r: Rect) {
        if button(
            ui,
            centered(r.left_top() + vec2(19., 20.), 34.),
            "back",
            '\u{e72b}',
            "返回  Esc",
            false,
        ) {
            self.view.go(self.view.last);
        }
        let dl = rect(r.left() + 49., r.top() + 4., 96., 32.);
        if pill(ui, dl, "桌面歌词", self.dl_enabled) {
            self.toggle_desktop();
        }
        let mode = rect(r.left() + 153., r.top() + 4., 84., 32.);
        if pill(
            ui,
            mode,
            if self.settings.spatial {
                "3D 浮动"
            } else {
                "平面歌词"
            },
            self.settings.spatial,
        ) {
            self.spatial.stop_preview();
            self.settings.spatial = !self.settings.spatial;
            self.settings.save();
        }
        let preview = rect(r.left() + 245., r.top() + 4., 86., 32.);
        if pill(
            ui,
            preview,
            if self.spatial.previewing() {
                "停止预览"
            } else {
                "预览 3D"
            },
            self.spatial.previewing(),
        ) {
            self.spatial.toggle_preview();
        }
        if self.spatial.previewing() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        let Some(t) = self.current.clone() else {
            middle(ui, r.center() - vec2(0., 54.), "还没有正在播放的歌曲", 17., TEXT);
            middle(
                ui,
                r.center() - vec2(0., 14.),
                "点击「预览 3D」试用桌面歌词，单击桌面空白处可改变落点",
                13.,
                DIM,
            );
            if pill(
                ui,
                Rect::from_center_size(r.center() + vec2(0., 30.), vec2(118., 34.)),
                "浏览推荐歌单",
                true,
            ) {
                self.view.go(Page::Home);
            }
            return;
        };
        let split = r.left() + r.width() * 0.43;
        let left = r.left() + r.width() * 0.203;
        let size = (r.width() * 0.334).min(r.height() - 164.).clamp(154., 376.);
        let cover = centered(pos2(left, r.center().y - 29.), size);
        for i in 1..=10 {
            ui.painter().rect_filled(
                cover.translate(vec2(0., 10.)).expand(i as f32 * 1.8),
                20 + i,
                Color32::from_black_alpha(6),
            );
        }
        self.cover(ui, cover, &t.cover, t.id, 21);
        let song = rect(cover.left(), cover.bottom() + 16., size, 33.);
        label(ui, song, &t.name, 22., TEXT, true);
        label(ui, song.translate(vec2(0., 32.)), &t.artists, 14., DIM, false);
        let tr = rect(r.right() - 64., r.top() + 4., 62., 32.);
        if pill(ui, tr, "翻译", self.settings.translation) {
            self.settings.translation = !self.settings.translation;
            self.settings.save();
            self.view.follow();
        }
        let adjustment = tr.left_center() - vec2(108., 0.);
        let minus = button(
            ui,
            centered(adjustment - vec2(60., 0.), 28.),
            "minus",
            '\u{e738}',
            "歌词延后 0.1 秒",
            false,
        );
        let plus = button(
            ui,
            centered(adjustment + vec2(60., 0.), 28.),
            "plus",
            '\u{e710}',
            "歌词提前 0.1 秒",
            false,
        );
        let reset = hit(ui, Rect::from_center_size(adjustment, vec2(87., 31.)), "offset")
            .on_hover_text("点击重置歌词时间")
            .clicked();
        if minus || plus || reset {
            self.settings.advance_ms = if reset {
                0
            } else {
                (self.settings.advance_ms + if plus { 100 } else { -100 }).clamp(-5000, 5000)
            };
            self.settings.save();
            self.view.follow();
        }
        middle(
            ui,
            adjustment,
            &format!("歌词 {:+.1}s", self.settings.advance_ms as f32 / 1000.),
            12.5,
            DIM,
        );
        let pane = rect(
            split + 4.,
            r.top() + 53.,
            r.right() - split - 10.,
            r.height() - 64.,
        );
        let Some(ly) = self.lyrics.as_ref().filter(|l| !l.lines.is_empty()) else {
            let msg = if self.lyric_track_id == t.id {
                "暂无歌词"
            } else {
                "正在加载歌词…"
            };
            middle(ui, pane.center(), msg, 16., DIM);
            return;
        };
        let now = ui.input(|i| i.time);
        if ui.rect_contains_pointer(pane)
            && ui.input(|i| i.raw_scroll_delta.y.abs() > 0.1 || i.pointer.primary_down())
        {
            self.view.manual_until = now + 4.;
            self.view.lyric_index = None;
        }
        let time = self.lyric_time();
        let index = ly.index_at(time);
        let manual = now < self.view.manual_until;
        let mut seek = None;
        let mut panel = child(ui, pane, "verses");
        let target = index.unwrap_or(0);
        let follow = !manual && self.view.lyric_index != Some(target);
        let translation = self.settings.translation;
        let advance = self.settings.advance_ms;
        ScrollArea::vertical()
            .id_salt(("lines", self.req))
            .auto_shrink([false, false])
            .show(&mut panel, |ui| {
                ui.add_space(pane.height() * 0.44);
                let width = pane.width() - 20.;
                let size = (width / 19.).clamp(17., 25.);
                for (i, line) in ly.lines.iter().enumerate() {
                    let current = index == Some(i);
                    let text = ui
                        .painter()
                        .layout(line.text.clone(), bold(size), TEXT, width - 26.);
                    let tr = line.translation.as_ref().filter(|_| translation).map(|s| {
                        ui.painter()
                            .layout(s.clone(), FontId::proportional(size * 0.69), DIM, width - 26.)
                    });
                    let h = text.size().y + tr.as_ref().map_or(0., |g| g.size().y + 5.) + 24.;
                    let (row, resp) = ui.allocate_exact_size(vec2(width, h), Sense::click());
                    if i == target && follow {
                        resp.scroll_to_me(Some(Align::Center));
                    }
                    if !ui.is_rect_visible(row) {
                        continue;
                    }
                    let p = row.min + vec2(13., 12.);
                    if resp.hovered() {
                        ui.painter().rect_filled(row, 11, white(16));
                    }
                    if current {
                        draw_words(ui.painter(), p, text.clone(), line, time, false);
                    } else {
                        let intensity = if resp.hovered() {
                            216
                        } else {
                            let d = ((row.center().y - pane.center().y) / pane.height()).abs();
                            (167. - d * 170.).clamp(72., 167.) as u8
                        };
                        ui.painter()
                            .galley_with_override_text_color(p, text.clone(), white(intensity));
                    }
                    if let Some(tr) = tr {
                        ui.painter().galley_with_override_text_color(
                            p + vec2(0., text.size().y + 5.),
                            tr,
                            if current { TEXT } else { white(112) },
                        );
                    }
                    let ms = lyrics::adjusted(line.time_ms, -advance);
                    if resp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(format!("跳到 {}", fmt_ms(ms)))
                        .clicked()
                    {
                        seek = Some(ms);
                    }
                }
                ui.add_space(pane.height() * 0.44);
            });
        if !manual {
            self.view.lyric_index = Some(target);
        }
        if manual
            && pill(
                ui,
                Rect::from_center_size(pane.right_bottom() - vec2(66., 22.), vec2(104., 32.)),
                "回到当前句",
                true,
            )
        {
            self.view.follow();
        }
        if let Some(ms) = seek {
            self.seek(ms);
        }
    }

    pub(crate) fn show_desktop_lyrics(&mut self, ctx: &Context) {
        let id = ViewportId::from_hash_of("dango_desktop_lyrics");
        let monitor = ctx
            .input(|i| i.viewport().monitor_size)
            .unwrap_or(vec2(1600., 900.));
        let w = (monitor.x - 60.).clamp(320., 1060.);
        let mut builder = ViewportBuilder::default()
            .with_title("Dango Music 桌面歌词")
            .with_inner_size([w, 146.])
            .with_decorations(false)
            .with_always_on_top()
            .with_resizable(false)
            .with_taskbar(false);
        let init = !self.dl_shown;
        if init {
            builder = builder.with_position([(monitor.x - w) * 0.5, (monitor.y - 230.).max(0.)]);
        }
        self.dl_shown = true;
        let ms = self.lyric_time();
        let cur = self.lyrics.as_ref().and_then(|l| l.current(ms));
        let mut close = false;
        ctx.show_viewport_immediate(id, builder, |ctx, _| {
            close = ctx.input(|i| i.viewport().close_requested());
            CentralPanel::default()
                .frame(Frame::NONE.fill(Color32::BLACK))
                .show(ctx, |ui| {
                    let r = ui.max_rect();
                    let resp = ui.interact(r, ui.id().with("move"), Sense::click_and_drag());
                    if resp.drag_started() {
                        ctx.send_viewport_cmd(Cmd::StartDrag);
                    }
                    if resp.secondary_clicked() {
                        close = true;
                    }
                    let Some(line) = cur else { return };
                    let p = ui.painter();
                    let g = fit(p, &line.text, 43., r.width() - 54., true);
                    let tr = line.translation.as_deref().filter(|_| self.settings.translation);
                    let center = r.center() - vec2(0., if tr.is_some() { 18. } else { 0. });
                    draw_words(p, center - g.size() / 2., g, line, ms, true);
                    if let Some(t) = tr {
                        let sub = fit(p, t, 23., r.width() - 48., false);
                        let origin = r.center() + vec2(0., 32.) - sub.size() / 2.;
                        p.galley_with_override_text_color(
                            origin + vec2(1., 2.),
                            sub.clone(),
                            Color32::from_rgb(26, 18, 38),
                        );
                        p.galley_with_override_text_color(origin, sub, Color32::from_rgb(225, 219, 255));
                    }
                });
        });
        if init && !crate::apply_lyrics_colorkey() {
            self.status = "桌面歌词透明窗口初始化失败，请重新打开桌面歌词".into();
            self.dl_enabled = false;
        }
        if close {
            self.toggle_desktop();
        }
    }
}
