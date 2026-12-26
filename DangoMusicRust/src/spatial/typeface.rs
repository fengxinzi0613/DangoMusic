//! 把字体轮廓栅格化为预乘 BGRA 字形。一个字素簇共用一个运动中心。
use super::scene::{font_size, Cue};
use crate::lyrics::Line;
use ab_glyph::{point, Font, FontVec, ScaleFont};
use std::{collections::HashMap, rc::Rc};
use unicode_segmentation::UnicodeSegmentation;

pub struct Glyph {
    pub w: usize,
    pub h: usize,
    pub pixels: Vec<[u8; 4]>,
    pub advance: f32,
    // 纹理中心相对于字形基线原点的坐标。
    cx: f32,
    cy: f32,
}

pub struct Letter {
    pub glyph: Rc<Glyph>,
    pub index: Option<usize>,
    pub x: f32,
    pub y: f32,
}
pub struct Layout {
    pub size: (f32, f32),
    pub letters: Vec<Letter>,
}

pub struct Typeface {
    font: FontVec,
    cache: HashMap<(String, u32), Rc<Glyph>>,
}

impl Typeface {
    pub fn new() -> Result<Self, String> {
        let root =
            std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()))
                .join("Fonts");
        let font = ["msyh.ttc", "msyhbd.ttc", "simhei.ttf", "segoeui.ttf"]
            .iter()
            .find_map(|f| FontVec::try_from_vec_and_index(std::fs::read(root.join(f)).ok()?, 0).ok())
            .ok_or("未找到适用的桌面字体")?;
        Ok(Self {
            font,
            cache: HashMap::new(),
        })
    }

    fn glyph(&mut self, text: &str, px: u32) -> Rc<Glyph> {
        let key = (text.to_owned(), px);
        if let Some(g) = self.cache.get(&key) {
            return g.clone();
        }
        if self.cache.len() >= 300 {
            self.cache.retain(|_, g| Rc::strong_count(g) > 1);
        }
        let em = px as f32;
        let scale = em * self.font.height_unscaled() / self.font.units_per_em().unwrap_or(2048.);
        let f = self.font.as_scaled(scale);
        let pad = (em * 0.16).ceil().max(4.) as i32;
        let mut advance = 0.;
        let mut rect = (0, 0, 0, 0);
        let mut outlines = Vec::new();
        for c in text
            .chars()
            .filter(|&c| !matches!(c, '\u{fe0f}' | '\u{fe0e}' | '\u{200d}'))
        {
            let mut g = f.scaled_glyph(c);
            g.position = point(advance, 0.);
            advance += f.h_advance(g.id);
            if let Some(outline) = self.font.outline_glyph(g) {
                let b = outline.px_bounds();
                rect = (
                    rect.0.min(b.min.x as i32),
                    rect.1.min(b.min.y as i32),
                    rect.2.max(b.max.x as i32),
                    rect.3.max(b.max.y as i32),
                );
                outlines.push(outline);
            }
        }
        let (x0, y0) = (rect.0 - pad, rect.1 - pad);
        let w = (rect.2 + pad - x0).clamp(1, 1024) as usize;
        let h = (rect.3 + pad - y0).clamp(1, 512) as usize;
        let mut mask = vec![0.; w * h];
        for outline in outlines {
            let b = outline.px_bounds();
            let x = (b.min.x as i32 - x0) as usize;
            let y = (b.min.y as i32 - y0) as usize;
            outline.draw(|i, j, a| {
                let (u, v) = (x + i as usize, y + j as usize);
                if u < w && v < h {
                    mask[v * w + u] = a.clamp(0., 1.);
                }
            });
        }
        let pixels = shade(&mask, w, h, em);
        let glyph = Rc::new(Glyph {
            w,
            h,
            pixels,
            advance,
            cx: x0 as f32 + w as f32 * 0.5,
            cy: y0 as f32 + h as f32 * 0.5,
        });
        self.cache.insert(key, glyph.clone());
        glyph
    }

    fn rows(&mut self, s: &str, px: u32, max: f32) -> Vec<Vec<(Rc<Glyph>, bool)>> {
        let chars: Vec<_> = s
            .graphemes(true)
            .take(512)
            .map(|t| (self.glyph(t, px), t.trim().is_empty()))
            .collect();
        let mut rows = Vec::new();
        let mut start = 0;
        while start < chars.len() {
            let mut end = start;
            let mut blank = start;
            let mut width = 0.;
            while end < chars.len() && (end == start || width + chars[end].0.advance <= max) {
                if chars[end].1 {
                    blank = end + 1;
                }
                width += chars[end].0.advance;
                end += 1;
            }
            if end < chars.len() && blank > start {
                end = blank;
            }
            rows.push(chars[start..end].to_vec());
            start = end;
        }
        rows
    }

    pub fn layout(&mut self, cue: &Cue, line: &Line, (w, h): (f32, f32), translation: bool) -> Layout {
        let mut px = font_size(cue, h) as u32;
        let limit = (w * 0.34).max(80.).min(px as f32 * 17.);
        let mut rows = self.rows(&line.text, px, limit);
        while rows.len() > 3 && px > 17 {
            px = (px as f32 * 0.87).floor() as u32;
            rows = self.rows(&line.text, px, limit);
        }
        let size = px as f32;
        let subsize = (size * 0.43).round().max(11.);
        let mut subs = line
            .translation
            .as_ref()
            .filter(|_| translation)
            .map_or_else(Vec::new, |s| self.rows(s, subsize as u32, limit));
        subs.truncate(2);
        let height = rows.len() as f32 * size * 1.18
            + if subs.is_empty() {
                0.
            } else {
                size * 0.20 + subs.len() as f32 * subsize * 1.27
            };
        let mut y = -height * 0.5;
        let mut width = 1f32;
        let mut letters = Vec::new();
        let mut index = 0;
        for (lines, sub) in [(rows, false), (subs, true)] {
            if sub {
                y += size * 0.20;
            }
            let fs = if sub { subsize } else { size };
            for row in lines {
                let len = row.iter().map(|(g, _)| g.advance).sum::<f32>();
                width = width.max(len);
                let mut x = -len / 2.;
                for (g, blank) in row {
                    if !blank {
                        letters.push(Letter {
                            x: x + g.cx,
                            y: y + fs * 0.90 + g.cy,
                            glyph: g.clone(),
                            index: (!sub).then_some(index),
                        });
                        if !sub {
                            index += 1;
                        }
                    }
                    x += g.advance;
                }
                y += fs * if sub { 1.27 } else { 1.18 };
            }
        }
        Layout {
            size: (width + size * 0.37, height + size * 0.20),
            letters,
        }
    }
}

// 先做一层深色细描边，再合成偏移的柔和阴影，避免在浅色壁纸上丢字。
fn shade(mask: &[f32], w: usize, h: usize, em: f32) -> Vec<[u8; 4]> {
    let mut edge = vec![0f32; w * h];
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let j = y * w + x;
            edge[j] = mask[j]
                .max(mask[j - 1])
                .max(mask[j + 1])
                .max(mask[j - w])
                .max(mask[j + w]);
        }
    }
    let mut blur = edge.clone();
    let mut tmp = vec![0.; w * h];
    let r = (em * 0.038).round().max(1.) as usize;
    let k = 1. / (2 * r + 1) as f32;
    for _ in 0..2 {
        for y in 0..h {
            for x in 0..w {
                tmp[y * w + x] = (x.saturating_sub(r)..=(x + r).min(w - 1))
                    .map(|i| blur[y * w + i])
                    .sum::<f32>()
                    * k;
            }
        }
        for y in 0..h {
            for x in 0..w {
                blur[y * w + x] = (y.saturating_sub(r)..=(y + r).min(h - 1))
                    .map(|i| tmp[i * w + x])
                    .sum::<f32>()
                    * k;
            }
        }
    }
    let dx = (em * 0.038).round() as usize;
    let dy = (em * 0.071).round() as usize;
    let mut out = vec![[0; 4]; w * h];
    for y in 0..h {
        let t = ((y as f32 - em * 0.15) / em).clamp(0., 1.);
        for x in 0..w {
            let j = y * w + x;
            let a = mask[j];
            let b = 0.48 * edge[j] * (em / 40.).clamp(0.4, 1.);
            let shadow = blur[y.saturating_sub(dy) * w + x.saturating_sub(dx)] * 0.69;
            let dark = (1. - a) * (b + shadow * (1. - b));
            out[j] = [
                (a * (247. - 37. * t) + dark * 27.) as u8,
                (a * (252. - 34. * t) + dark * 16.) as u8,
                (a * (255. - 26. * t) + dark * 20.) as u8,
                ((a + dark) * 255.) as u8,
            ];
        }
    }
    out
}

pub fn ring() -> Rc<Glyph> {
    let mut pixels = Vec::new();
    for y in 0..128 {
        for x in 0..128 {
            let d = (x as f32 - 63.5).hypot(y as f32 - 63.5);
            let e = (d - 51.).abs();
            let a = (2. - e).clamp(0., 1.).max((5.5 - d).clamp(0., 0.8));
            let glow = (-e * 0.29).exp() * 0.84;
            pixels.push([
                (255. * a + 235. * glow * (1. - a)) as u8,
                (249. * a + 134. * glow * (1. - a)) as u8,
                (231. * a + 51. * glow * (1. - a)) as u8,
                ((a + glow * (1. - a)) * 255.) as u8,
            ]);
        }
    }
    Rc::new(Glyph {
        w: 128,
        h: 128,
        pixels,
        advance: 128.,
        cx: 0.,
        cy: 0.,
    })
}
