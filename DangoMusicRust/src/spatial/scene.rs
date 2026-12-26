//! 把音频时间转换为歌词的字形起点、空间位置和姿态。所有动作都可随进度条倒回。
use crate::lyrics::{Line, Lyrics};
use unicode_segmentation::UnicodeSegmentation;

pub const FADE: u64 = 320;
const SLOTS: [(f32, f32); 6] = [
    (-0.109, -0.117),
    (0.109, -0.117),
    (0.105, 0.106),
    (-0.105, 0.106),
    (0., -0.188),
    (0., 0.169),
];

pub struct Cue {
    pub line: usize,
    pub start: u64,
    pub starts: Vec<u64>,
    pub fade: u64,
    pub hide: u64,
    pub anchor: (f32, f32),
    pub depth: f32,
}

// YRC 的时间标签可覆盖多个字。先按字素簇分段，再在同一标签内分配起唱时间。
fn onsets(line: &Line, next: u64) -> Vec<u64> {
    let mut first = 0;
    let chars: Vec<_> = line
        .text
        .graphemes(true)
        .filter_map(|g| {
            let offset = first;
            first += g.chars().count();
            (!g.trim().is_empty()).then_some(offset)
        })
        .collect();
    let n = chars.len();
    let group = if n <= 6 {
        2
    } else if n <= 12 {
        3
    } else {
        4
    };
    let step =
        220.min(next.saturating_sub(line.time_ms) / 2 / ((n.saturating_sub(1) / group).max(1) as u64));
    let mut previous = line.time_ms;
    chars
        .iter()
        .enumerate()
        .map(|(i, &pos)| {
            let idx = line.words.partition_point(|w| w.end <= pos);
            let time = match line.words.get(idx).filter(|w| w.first <= pos) {
                Some(w) => {
                    let a = chars.partition_point(|&c| c < w.first);
                    let b = chars.partition_point(|&c| c < w.end);
                    let end = line.words.get(idx + 1).map_or(next, |w| w.start.min(next));
                    let dur = w.duration.min(end.saturating_sub(w.start));
                    w.start
                        .saturating_add(dur.saturating_mul((i - a) as u64) / (b - a).max(1) as u64)
                }
                None => line.time_ms.saturating_add((i / group) as u64 * step),
            };
            previous = previous.max(time.min(next.saturating_sub(1)));
            previous
        })
        .collect()
}

pub fn schedule(lyrics: &Lyrics, focus: (f32, f32)) -> Vec<Cue> {
    let mut cues = Vec::<Cue>::new();
    for (index, l) in lyrics.lines.iter().enumerate() {
        let start = l.time_ms;
        let next = lyrics.lines.get(index + 1).map(|l| l.time_ms);
        if next == Some(start) || l.text.trim().is_empty() {
            continue;
        }
        let fallback = start.saturating_add(4200);
        let starts = onsets(l, next.unwrap_or(u64::MAX));
        let Some(&last) = starts.last() else { continue };
        let (fade, hide) = if let Some(t) = next {
            let end = lyrics.lines.get(index + 2).map_or(u64::MAX, |l| l.time_ms);
            (t, t.saturating_add(FADE).min(end))
        } else {
            let sung = l
                .words
                .last()
                .map_or(start, |w| w.start.saturating_add(w.duration));
            let end = fallback.max(last.max(sung).saturating_add(800));
            (end.saturating_sub(FADE), end)
        };
        let hash = l
            .text
            .encode_utf16()
            .fold(index as u32, |v, c| v.wrapping_mul(31).wrapping_add(c as u32));
        let prev = cues.last().map(|v| v.anchor);
        let mut best = None;
        for j in 0..SLOTS.len() {
            let (dx, dy) = SLOTS[(hash as usize + j) % SLOTS.len()];
            let p = ((focus.0 + dx).clamp(0.18, 0.82), (focus.1 + dy).clamp(0.12, 0.86));
            let dist = prev.map_or(1., |(x, y)| (x - p.0).abs() + 1.4 * (y - p.1).abs());
            if best.is_none_or(|(d, _)| dist > d) {
                best = Some((dist, p));
            }
            // 优先错开两行的高度，避免长句交叠。
            if prev.is_none_or(|(_, y)| (y - p.1).abs() >= 0.18) {
                best = Some((dist, p));
                break;
            }
        }
        cues.push(Cue {
            line: index,
            start,
            starts,
            fade,
            hide,
            anchor: best.unwrap().1,
            depth: [11.3, 13.4, 12.1][index % 3],
        });
    }
    cues
}

#[derive(Clone, Copy)]
pub struct Pose {
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub alpha: f32,
}

pub fn focal(height: f32) -> f32 {
    height * 0.5 / 29f32.to_radians().tan()
}
pub fn font_size(cue: &Cue, height: f32) -> f32 {
    (focal(height) * 0.54 / cue.depth).clamp(19., 75.).floor()
}

fn ease(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powi(3)
}

impl Cue {
    pub fn pose(
        &self,
        ms: u64,
        focus: (f32, f32),
        screen: (f32, f32),
        layout: (f32, f32),
        moved: Option<f32>,
    ) -> Pose {
        let (w, h) = screen;
        let (lw, lh) = layout;
        let age = ms.saturating_sub(self.start) as f32 / 1000.;
        let arrival = ease(moved.unwrap_or(age + 0.07) / 0.507);
        let exit = ms.saturating_sub(self.fade) as f32 / self.hide.saturating_sub(self.fade).max(1) as f32;
        let depth = self.depth * (1.23 - 0.23 * arrival) + exit * 1.5;
        let f = focal(h);
        let scale = (f * 0.54 / (depth * font_size(self, h)))
            .min(w * 0.46 / lw)
            .min(h * 0.45 / lh);
        let mx = (lw * scale * 0.58 + 15.).min(w * 0.5);
        let my = (lh * scale * 0.60 + 16.).min(h * 0.5);
        let tx = (self.anchor.0 * w).clamp(mx, w - mx);
        let ty = (self.anchor.1 * h).clamp(my, h - my);
        let drift = (age * 1.4 + self.anchor.0 * 8.).sin() * 2.2 * arrival;
        let x = focus.0 * w * (1. - arrival) + tx * arrival + drift;
        let y = focus.1 * h * (1. - arrival) + ty * arrival - exit * 10. - drift * 0.45;
        let dir = if self.anchor.0 >= focus.0 { 1. } else { -1. };
        let yaw = ((tx - w * 0.5).atan2(f) * 0.40).clamp(-0.18, 0.18) + dir * (1. - arrival) * 0.22;
        let pitch = 0.05 + (1. - arrival) * 0.15 - (ty / h - 0.5) * 0.10;
        Pose {
            x,
            y,
            scale,
            yaw,
            pitch,
            alpha: (1. - exit) * (1. - exit * 0.30),
        }
    }

    // (水平偏移, 垂直偏移, 缩放, 不透明度)，翻译与最后一个字同时入场。
    pub fn motion(&self, index: Option<usize>, ms: u64) -> Option<(f32, f32, f32, f32)> {
        let onset = match index {
            Some(i) => *self.starts.get(i)?,
            None => *self.starts.last()?,
        };
        if ms < onset || ms >= self.hide || onset >= self.fade {
            return None;
        }
        let age = ms - onset;
        let reveal = ease(age as f32 / 145.);
        let Some(i) = index else {
            return Some((0., (1. - reveal) * 0.10, 1., 0.5 + reveal * 0.14));
        };
        let alpha = 0.82 + reveal * 0.18;
        let step = age / 160;
        if step == 0 {
            return Some((0., 0., 1., alpha));
        }
        let time = step as f32 * 0.16;
        let phase = (self.start % 1000) as f32 * std::f32::consts::TAU / 1000. + i as f32 * 2.4;
        let pace = 1. + phase.sin() * 0.23;
        Some((
            (time * 5.8 * pace + phase).sin() * 0.063 * pace,
            (time * 8.1 * pace - phase * 1.7).sin() * (0.082 / pace),
            1. + (time * 6.8 / pace + phase * 0.75 + 0.9).sin() * 0.095,
            alpha,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::{parse_lrc, parse_yrc};
    #[test]
    fn exact_time_translation_and_rewind() {
        let l = Lyrics {
            lines: parse_yrc("[1000,1500](1000,600,0)甲乙(1800,700,0)丙\n[2600,300](2600,300,0)丁"),
        };
        let c = schedule(&l, (0.5, 0.51));
        assert_eq!(c[0].starts, [1000, 1300, 1800]);
        assert!(c[0].motion(None, 1799).is_none());
        assert!(c[0].motion(None, 1800).is_some());
        assert!(c[0].motion(Some(1), 2919).is_some());
        assert!(c[0].motion(Some(1), 2920).is_none());
        assert!(c[0].motion(Some(1), 1299).is_none());
        assert!(c[1].motion(Some(0), 6800).is_none());
    }
    #[test]
    fn grouped_and_duplicate() {
        let l = Lyrics {
            lines: parse_lrc("[00:02.0]重复\n[00:02.0]甲乙 丙丁\n[00:03.0]下一段"),
        };
        let c = schedule(&l, (0.5, 0.51));
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].starts, [2000, 2000, 2220, 2220]);
        assert_ne!(c[0].anchor, c[1].anchor);
    }
}
