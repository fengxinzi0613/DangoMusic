use super::*;
use crate::netease::Track;

fn nav(ui: &Ui, r: Rect, key: impl std::hash::Hash, glyph: char, text: &str, selected: bool) -> Response {
    let resp = hit(ui, r, key);
    if selected {
        glass(ui, r, 12, 32);
    } else if resp.hovered() {
        ui.painter().rect_filled(r, 12, white(14));
    }
    icon(
        ui,
        r.left_center() + vec2(21., 0.),
        glyph,
        15.,
        if selected { ACCENT } else { DIM },
    );
    label(
        ui,
        rect(r.left() + 42., r.top(), r.width() - 52., r.height()),
        text,
        14.,
        if selected || resp.hovered() {
            TEXT
        } else {
            white(183)
        },
        selected,
    );
    resp
}

fn search(ui: &mut Ui, r: Rect, s: &mut String, hint: &str, key: &str, focus: bool) -> bool {
    glass(ui, r, 12, 15);
    let submit = hit(ui, rect(r.left(), r.top(), 33., r.height()), (key, "go"))
        .on_hover_text("搜索")
        .clicked();
    icon(ui, r.left_center() + vec2(18., 0.), '\u{e721}', 14., DIM);
    let area = rect(r.left() + 34., r.center().y - 11., r.width() - 60., 23.);
    let resp = ui.put(
        area,
        TextEdit::singleline(s)
            .id_source(key)
            .desired_width(area.width())
            .font(FontId::proportional(14.))
            .hint_text(hint)
            .frame(false),
    );
    if focus {
        resp.request_focus();
    }
    if !s.is_empty()
        && button(
            ui,
            centered(r.right_center() - vec2(14., 0.), 22.),
            key,
            '\u{e711}',
            "清空",
            false,
        )
    {
        s.clear();
        resp.request_focus();
    }
    submit || (resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
}

impl App {
    pub(super) fn sidebar(&mut self, ui: &mut Ui, side: Rect) {
        let ctx = ui.ctx().clone();
        let x = side.left() + 10.;
        let w = side.width() - 20.;
        let y = side.top() + 13.;
        let focus = std::mem::take(&mut self.view.focus_search);
        if search(
            ui,
            rect(x, y, w, 38.),
            &mut self.search_text,
            "搜索歌曲或歌手",
            "search",
            focus,
        ) {
            self.do_search(&ctx);
        }
        label(ui, rect(x + 12., y + 51., w, 20.), "DANGO MUSIC", 11., DIM, true);
        let daily = self.view.page == Page::List
            && self.selected_playlist.is_none()
            && self.list_title == "每日推荐";
        for (i, (name, glyph, on)) in [
            ("首页", '\u{e80f}', self.view.page == Page::Home),
            ("每日推荐", '\u{e787}', daily),
            ("正在播放", '\u{e8d6}', self.view.page == Page::Lyrics),
            ("播放队列", '\u{e142}', self.view.page == Page::Queue),
        ]
        .into_iter()
        .enumerate()
        {
            let row = rect(x, y + 76. + 40. * i as f32, w, 36.);
            if nav(ui, row, ("main", i), glyph, name, on).clicked() {
                match i {
                    0 => self.view.go(Page::Home),
                    1 => self.load_daily(&ctx),
                    2 => self.view.go(Page::Lyrics),
                    _ => self.view.go(Page::Queue),
                }
            }
            if i == 3 && !self.queue.tracks.is_empty() {
                middle(
                    ui,
                    row.right_center() - vec2(24., 0.),
                    &self.queue.tracks.len().to_string(),
                    11.5,
                    DIM,
                );
            }
        }
        label(ui, rect(x + 12., y + 248., w, 20.), "我的歌单", 12., DIM, true);
        let bottom = side.bottom() - 102.;
        let mut panel = child(ui, rect(x, y + 276., w, bottom - y - 284.), "mine");
        let mut choice = None;
        if self.my_playlists.is_empty() {
            let tip = if self.account.is_some() {
                "暂无歌单"
            } else {
                "登录后同步网易云歌单"
            };
            label(
                &panel,
                rect(x + 12., y + 277., w - 18., 26.),
                tip,
                12.5,
                DIM,
                false,
            );
        } else {
            ScrollArea::vertical()
                .id_salt("mine")
                .auto_shrink([false, false])
                .show_rows(&mut panel, 31., self.my_playlists.len(), |ui, range| {
                    for i in range {
                        let p = &self.my_playlists[i];
                        let (r, _) = ui.allocate_exact_size(vec2(w - 4., 31.), Sense::hover());
                        let selected = self.view.page == Page::List && self.selected_playlist == Some(p.id);
                        let glyph = if i == 0 { '\u{eb51}' } else { '\u{e90b}' };
                        if nav(ui, r, p.id, glyph, &p.name, selected)
                            .on_hover_text(format!("{} · {} 首", p.name, p.count))
                            .clicked()
                        {
                            choice = Some(p.clone());
                        }
                    }
                });
        }
        if let Some(p) = choice {
            self.open_playlist(&p, &ctx);
        }
        let dl = rect(x, bottom, w, 38.);
        if nav(ui, dl, "desktop", '\u{e8f2}', "桌面歌词", false).clicked() {
            self.toggle_desktop();
        }
        let switch = Rect::from_center_size(dl.right_center() - vec2(29., 0.), vec2(33., 18.));
        ui.painter()
            .rect_filled(switch, 9, if self.dl_enabled { ACCENT } else { white(46) });
        ui.painter().circle_filled(
            switch.center() + vec2(if self.dl_enabled { 7.5 } else { -7.5 }, 0.),
            6.5,
            Color32::WHITE,
        );
        ui.painter()
            .hline(x + 6.0..=x + w - 6., bottom + 45., Stroke::new(1_f32, white(21)));
        let account = rect(x, bottom + 52., w, 42.);
        if let Some(acc) = self.account.clone() {
            self.cover(
                ui,
                centered(account.left_center() + vec2(21., 0.), 32.),
                &acc.avatar,
                acc.user_id,
                16,
            );
            label(
                ui,
                rect(x + 47., account.top(), w - 84., 42.),
                &acc.nickname,
                13.,
                TEXT,
                true,
            );
            if button(
                ui,
                centered(account.right_center() - vec2(17., 0.), 30.),
                "logout",
                '\u{e8ac}',
                "退出登录",
                false,
            ) {
                self.logout();
            }
        } else if nav(ui, account, "login", '\u{e77b}', "扫码登录", false).clicked() {
            self.start_login(&ctx);
        }
    }

    pub(super) fn home(&mut self, ui: &mut Ui, r: Rect) {
        let ctx = ui.ctx().clone();
        let x = r.left() + 5.;
        let y = r.top();
        label(
            ui,
            rect(x, y + 4., r.width() - 65., 40.),
            "欢迎来到 Dango Music",
            25.,
            Color32::WHITE,
            true,
        );
        let sub = if self.home_loading {
            "正在加载推荐歌单…".to_owned()
        } else {
            format!("推荐歌单  ·  {} 张", self.rec_playlists.len())
        };
        label(ui, rect(x, y + 44., 330., 24.), &sub, 13., DIM, false);
        if button(
            ui,
            centered(pos2(r.right() - 23., y + 34.), 34.),
            "refresh",
            '\u{e72c}',
            "刷新推荐",
            false,
        ) && !self.home_loading
        {
            self.load_rec_playlists(&ctx);
        }
        if !self.home_loading && self.rec_playlists.is_empty() {
            middle(ui, r.center() - vec2(0., 20.), "暂时没有收到推荐歌单", 16., DIM);
            if pill(
                ui,
                Rect::from_center_size(r.center() + vec2(0., 23.), vec2(110., 34.)),
                "重新加载",
                true,
            ) {
                self.load_rec_playlists(&ctx);
            }
            return;
        }
        let area = rect(x, y + 79., r.width() - 6., r.height() - 79.);
        let mut panel = child(ui, area, "grid");
        let gap = 19.;
        let cols = ((area.width() / 165.).floor() as usize).clamp(3, 8);
        let size = ((area.width() - 12. + gap) / cols as f32 - gap).floor();
        let height = size + 59.;
        let mut open = None;
        let count = if self.home_loading && self.rec_playlists.is_empty() {
            cols * 2
        } else {
            self.rec_playlists.len()
        };
        ScrollArea::vertical()
            .id_salt("cards")
            .auto_shrink([false, false])
            .show_rows(&mut panel, height, count.div_ceil(cols), |ui, range| {
                for row in range {
                    let (strip, _) =
                        ui.allocate_exact_size(vec2(area.width() - 12., height), Sense::hover());
                    for col in 0..cols {
                        let i = row * cols + col;
                        if i >= count {
                            break;
                        }
                        let x = strip.left() + col as f32 * (size + gap);
                        let cover = rect(x, strip.top(), size, size);
                        let Some(p) = self.rec_playlists.get(i).cloned() else {
                            glass(ui, cover, 14, 9);
                            continue;
                        };
                        let resp = hit(ui, rect(x, strip.top(), size, size + 46.), ("album", i));
                        self.cover(ui, cover, &p.cover, p.id, 13);
                        if resp.hovered() {
                            ui.painter().rect_filled(cover, 13, Color32::from_black_alpha(36));
                            let c = cover.right_bottom() - vec2(25., 25.);
                            ui.painter().circle_filled(c, 16., ACCENT);
                            icon(ui, c, '\u{e72a}', 15., Color32::WHITE);
                        }
                        let mut job = egui::text::LayoutJob::simple(
                            p.name.clone(),
                            FontId::proportional(14.),
                            TEXT,
                            size,
                        );
                        job.wrap.max_rows = 2;
                        job.wrap.break_anywhere = true;
                        let g = ui.painter().layout_job(job);
                        ui.painter().galley(cover.left_bottom() + vec2(0., 8.), g, TEXT);
                        if resp.on_hover_text(&p.name).clicked() {
                            open = Some(p);
                        }
                    }
                }
            });
        if let Some(p) = open {
            self.open_playlist(&p, &ctx);
        }
    }

    pub(super) fn list(&mut self, ui: &mut Ui, r: Rect) {
        let ctx = ui.ctx().clone();
        let queue = self.view.page == Page::Queue;
        let (x, y) = (r.left() + 5., r.top() + 9.);
        let title = if queue { "播放队列" } else { &self.list_title };
        let filtering = !queue && self.items.len() > 1;
        let tw = r.width() - if filtering { 335. } else { 138. };
        label(ui, rect(x + 115., y, tw, 34.), title, 22., TEXT, true);
        if filtering {
            search(
                ui,
                rect(r.right() - 190., y, 185., 32.),
                &mut self.view.filter,
                "筛选此列表",
                "filter",
                false,
            );
        }
        let filter = self.view.filter.trim().to_lowercase();
        let tracks = if queue { &self.queue.tracks } else { &self.items };
        let key = (self.list_req, queue, tracks.len());
        let indices = if let Some((prev, q, entries)) = &self.view.filtered {
            if key == *prev && q == &filter {
                Some(entries.clone())
            } else {
                None
            }
        } else {
            None
        };
        let indices = indices.unwrap_or_else(|| {
            let rows: std::sync::Arc<[usize]> = (0..tracks.len())
                .filter(|&i| queue || matches_filter(&tracks[i], &filter))
                .collect();
            self.view.filtered = Some((key, filter.clone(), rows.clone()));
            rows
        });
        let count = format!("{} 首", indices.len());
        label(ui, rect(x + 116., y + 35., 140., 22.), &count, 13., DIM, false);
        let list_cover = if queue {
            None
        } else {
            self.selected_playlist.and_then(|id| {
                self.my_playlists
                    .iter()
                    .chain(&self.rec_playlists)
                    .find(|p| p.id == id)
                    .map(|p| p.cover.clone())
            })
        };
        let url = list_cover
            .filter(|s| !s.is_empty())
            .or_else(|| tracks.first().map(|t| t.cover.clone()))
            .unwrap_or_default();
        self.cover(ui, rect(x, y, 98., 98.), &url, 0, 14);
        if !queue && self.list_loading {
            Spinner::new()
                .color(ACCENT)
                .paint_at(ui, centered(r.center(), 28.));
            return;
        }
        if indices.is_empty() {
            let text = if queue {
                "队列里还没有歌曲"
            } else if self.list_error.is_some() {
                "歌单加载失败"
            } else if !filter.is_empty() {
                "没有匹配的歌曲"
            } else {
                "没有找到歌曲"
            };
            middle(ui, r.center(), text, 16., DIM);
            if !queue
                && self.list_error.is_some()
                && pill(
                    ui,
                    Rect::from_center_size(r.center() + vec2(0., 44.), vec2(96., 32.)),
                    "重试",
                    true,
                )
            {
                if let Some(id) = self.selected_playlist {
                    self.request_list(self.list_title.clone(), Some(id), &ctx, move |c| {
                        c.playlist_tracks(id)
                    });
                } else if self.list_title == "每日推荐" {
                    self.load_daily(&ctx);
                } else {
                    if let Some(q) = self
                        .list_title
                        .strip_prefix("搜索「")
                        .and_then(|v| v.strip_suffix('」'))
                    {
                        self.search_text = q.to_owned();
                    }
                    self.do_search(&ctx);
                }
            }
            return;
        }
        let mut play = None;
        let mut add = None;
        let mut remove = None;
        if pill(ui, rect(x + 115., y + 64., 101., 33.), "播放全部", true) {
            // Choose among the displayed rows, so an active filter is respected.
            play = crate::queue::Queue::play_all_start(indices.len(), self.settings.mode);
        }
        if pill(ui, rect(x + 225., y + 64., 101., 33.), "定位当前", false) {
            self.view.locate = true;
        }
        if queue {
            let txt = if self.view.confirm_clear {
                "确认清空"
            } else {
                "清空队列"
            };
            if pill(ui, rect(r.right() - 100., y + 64., 94., 33.), txt, false) {
                if self.view.confirm_clear {
                    self.clear_audio();
                    self.queue = Default::default();
                    self.view.confirm_clear = false;
                    return;
                }
                self.view.confirm_clear = true;
            }
        }
        let ty = y + 124.;
        let current = self.current.as_ref().map(|t| t.id);
        let selected = |i: usize| {
            if queue {
                current.is_some() && i == self.queue.pos
            } else {
                Some(self.items[i].id) == current
            }
        };
        let selected_row = indices.iter().position(|&i| selected(i));
        let album_x = x + (r.width() * 0.53).floor();
        let time_x = r.right() - 106.;
        for (left, text) in [
            (x + 14., "#"),
            (x + 98., "歌曲 / 歌手"),
            (album_x, "专辑"),
            (time_x, "时长"),
        ] {
            label(ui, rect(left, ty - 12., 120., 24.), text, 12., DIM, true);
        }
        ui.painter()
            .hline(x..=r.right() - 7., ty + 18., Stroke::new(1_f32, white(20)));
        let area = rect(x, ty + 23., r.width() - 5., r.bottom() - ty - 23.);
        let mut panel = child(ui, area, "tracks");
        let mut scroller = ScrollArea::vertical()
            .id_salt((
                queue,
                if queue { 0 } else { self.list_req },
                if queue { "" } else { &filter },
            ))
            .auto_shrink([false, false]);
        if self.view.locate {
            if let Some(index) = selected_row {
                scroller = scroller
                    .vertical_scroll_offset((index as f32 * 60. + 27. - area.height() / 2.).max(0.));
            } else if !queue {
                self.status = "当前歌曲不在这个列表中".into();
            }
            self.view.locate = false;
        }
        scroller.show_rows(&mut panel, 54., indices.len(), |ui, range| {
            for row in range {
                let i = indices[row];
                let t = if queue {
                    self.queue.tracks[i].clone()
                } else {
                    self.items[i].clone()
                };
                let active = selected_row == Some(row);
                let (line, _) = ui.allocate_exact_size(vec2(area.width() - 12., 54.), Sense::hover());
                let p = line.left_center();
                let resp = hit(ui, rect(p.x, line.top(), line.width() - 42., 54.), ("song", i));
                let hover = ui.rect_contains_pointer(line);
                if active {
                    glass(ui, line, 12, 29);
                } else if hover {
                    ui.painter().rect_filled(line, 12, white(13));
                }
                if active || resp.hovered() {
                    icon(
                        ui,
                        p + vec2(19., 0.),
                        if active { '\u{e8d6}' } else { '\u{e768}' },
                        14.,
                        ACCENT,
                    );
                } else {
                    middle(ui, p + vec2(19., 0.), &(row + 1).to_string(), 12., DIM);
                }
                self.cover(ui, centered(p + vec2(64., 0.), 40.), &t.cover, t.id, 7);
                let width = album_x - p.x - 119.;
                label(
                    ui,
                    rect(p.x + 98., p.y - 22., width, 24.),
                    &t.name,
                    14.5,
                    if active { ACCENT } else { TEXT },
                    active,
                );
                label(
                    ui,
                    rect(p.x + 98., p.y + 2., width, 20.),
                    &t.artists,
                    12.,
                    DIM,
                    false,
                );
                label(
                    ui,
                    rect(album_x, p.y - 12., time_x - album_x - 19., 24.),
                    &t.album,
                    13.,
                    DIM,
                    false,
                );
                label(
                    ui,
                    rect(time_x, p.y - 12., 55., 24.),
                    &t.duration_text(),
                    12.,
                    DIM,
                    false,
                );
                if resp
                    .on_hover_text(format!("{} · {}", t.name, t.artists))
                    .clicked()
                {
                    play = Some(row);
                }
                if hover || queue {
                    let action = centered(line.right_center() - vec2(19., 0.), 30.);
                    if button(
                        ui,
                        action,
                        &format!("edit-{i}"),
                        if queue { '\u{e711}' } else { '\u{e710}' },
                        if queue {
                            "从队列移除"
                        } else {
                            "加入播放队列"
                        },
                        false,
                    ) {
                        if queue {
                            remove = Some(i);
                        } else {
                            add = Some(t);
                        }
                    }
                }
            }
        });
        if let Some(row) = play {
            if !queue {
                self.queue.tracks = indices.iter().map(|&i| self.items[i].clone()).collect();
            }
            self.play_selected(row, &ctx);
        }
        if let Some(t) = add {
            self.status = format!("已加入队列 · {}", t.name);
            self.queue.tracks.push(t);
            self.queue.reset_order();
        }
        if let Some(i) = remove {
            if self.queue.remove(i) && self.current.is_some() {
                if self.queue.tracks.is_empty() {
                    self.clear_audio();
                } else {
                    self.start_track(self.queue.pos, &ctx);
                }
            }
        }
    }
}

fn matches_filter(t: &Track, q: &str) -> bool {
    q.is_empty()
        || [&t.name, &t.artists, &t.album]
            .iter()
            .any(|s| s.to_lowercase().contains(q))
}
