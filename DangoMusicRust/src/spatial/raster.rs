//! 每个字形是一张三维平面上的小纹理。按深度从远到近合成，只输出可见的矩形。
use super::{
    scene::{self, Cue, Pose},
    typeface::{self, Glyph, Layout, Typeface},
};
use crate::lyrics::Lyrics;
use std::{collections::HashMap, rc::Rc};

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub right: i32,
    pub bottom: i32,
}
impl Bounds {
    pub fn w(self) -> i32 {
        self.right - self.x
    }
    pub fn h(self) -> i32 {
        self.bottom - self.y
    }
    pub fn empty(self) -> bool {
        self.w() <= 0 || self.h() <= 0
    }
    fn join(self, b: Self) -> Self {
        if b.empty() {
            return self;
        }
        if self.empty() {
            return b;
        }
        Self {
            x: self.x.min(b.x),
            y: self.y.min(b.y),
            right: self.right.max(b.right),
            bottom: self.bottom.max(b.bottom),
        }
    }
    fn clip(self, b: Self) -> Self {
        Self {
            x: self.x.max(b.x),
            y: self.y.max(b.y),
            right: self.right.min(b.right),
            bottom: self.bottom.min(b.bottom),
        }
    }
}

#[derive(Clone, Copy)]
struct Plane {
    x: f32,
    y: f32,
    cx: f32,
    cy: f32,
    f: f32,
    ax: f32,
    az: f32,
    bx: f32,
    by: f32,
    bz: f32,
}
impl Plane {
    fn new(p: Pose, (w, h): (f32, f32)) -> Self {
        let (sy, cy) = p.yaw.sin_cos();
        let (sp, cp) = p.pitch.sin_cos();
        Self {
            x: p.x,
            y: p.y,
            cx: w * 0.5,
            cy: h * 0.5,
            f: scene::focal(h),
            ax: cy,
            az: sy,
            bx: -sy * sp,
            by: cp,
            bz: cy * sp,
        }
    }
    fn project(self, u: f32, v: f32) -> (f32, f32) {
        let k = self.f / (self.f + self.az * u + self.bz * v);
        (
            self.cx + (self.x - self.cx + self.ax * u + self.bx * v) * k,
            self.cy + (self.y - self.cy + self.by * v) * k,
        )
    }
    // 用相机射线和平面的交点恢复局部坐标，避免仿射贴图在旋转时出现斜线接缝。
    #[inline]
    fn unproject(self, x: f32, y: f32) -> (f32, f32) {
        let (sx, sy) = ((x - self.cx) / self.f, (y - self.cy) / self.f);
        let (a, b, c, d) = (
            self.ax - sx * self.az,
            self.bx - sx * self.bz,
            -sy * self.az,
            self.by - sy * self.bz,
        );
        let inv = 1. / (a * d - b * c);
        (
            (d * (x - self.x) - b * (y - self.y)) * inv,
            (a * (y - self.y) - c * (x - self.x)) * inv,
        )
    }
}

struct Sprite {
    plane: Plane,
    glyph: Rc<Glyph>,
    uv: (f32, f32),
    inverse: f32,
    alpha: f32,
    clip: Bounds,
}

impl Sprite {
    fn new(
        plane: Plane,
        glyph: &Rc<Glyph>,
        x: f32,
        y: f32,
        scale: f32,
        alpha: f32,
        screen: Bounds,
    ) -> Self {
        let w = glyph.w as f32 * scale * 0.5;
        let h = glyph.h as f32 * scale * 0.5;
        let mut b = Bounds {
            x: screen.right,
            y: screen.bottom,
            right: 0,
            bottom: 0,
        };
        for (u, v) in [(x - w, y - h), (x + w, y - h), (x - w, y + h), (x + w, y + h)] {
            let (px, py) = plane.project(u, v);
            b.x = b.x.min(px.floor() as i32);
            b.y = b.y.min(py.floor() as i32);
            b.right = b.right.max(px.ceil() as i32);
            b.bottom = b.bottom.max(py.ceil() as i32);
        }
        Self {
            plane,
            glyph: glyph.clone(),
            uv: (x - w, y - h),
            inverse: 1. / scale,
            alpha,
            clip: b.clip(screen),
        }
    }

    fn draw(&self, out: &mut Frame) {
        let b = self.clip;
        let g = &self.glyph;
        let stride = out.bounds.w() as usize;
        for y in b.y..b.bottom {
            let row = (y - out.bounds.y) as usize * stride;
            for x in b.x..b.right {
                let (u, v) = self.plane.unproject(x as f32 + 0.5, y as f32 + 0.5);
                let (u, v) = (
                    (u - self.uv.0) * self.inverse - 0.5,
                    (v - self.uv.1) * self.inverse - 0.5,
                );
                if u < 0. || v < 0. || u >= (g.w - 1) as f32 || v >= (g.h - 1) as f32 {
                    continue;
                }
                let (i, j) = (u as usize, v as usize);
                let (fx, fy) = (u - i as f32, v - j as f32);
                let k = j * g.w + i;
                let [p, q, r, s] = [
                    g.pixels[k],
                    g.pixels[k + 1],
                    g.pixels[k + g.w],
                    g.pixels[k + g.w + 1],
                ];
                if p[3] | q[3] | r[3] | s[3] == 0 {
                    continue;
                }
                let sample = |c: usize| {
                    let a = p[c] as f32 * (1. - fx) + q[c] as f32 * fx;
                    let b = r[c] as f32 * (1. - fx) + s[c] as f32 * fx;
                    (a * (1. - fy) + b * fy) * self.alpha
                };
                let dst = &mut out.data[row + (x - out.bounds.x) as usize];
                let keep = 1. - sample(3) / 255.;
                for c in 0..4 {
                    dst[c] = (sample(c) + keep * dst[c] as f32 + 0.5) as u8;
                }
            }
        }
    }
}

#[derive(Default)]
pub struct Frame {
    pub bounds: Bounds,
    pub data: Vec<[u8; 4]>,
}

impl Frame {
    pub fn exclude(&mut self, area: Bounds) {
        let cut = self.bounds.clip(area);
        if cut.empty() {
            return;
        }
        if cut == self.bounds {
            self.bounds = Bounds::default();
            return;
        }
        for y in cut.y..cut.bottom {
            let a = ((y - self.bounds.y) * self.bounds.w() + cut.x - self.bounds.x) as usize;
            self.data[a..a + cut.w() as usize].fill([0; 4]);
        }
    }
}

pub struct Renderer {
    font: Typeface,
    ring: Rc<Glyph>,
    cues: Vec<Cue>,
    layouts: HashMap<usize, Layout>,
    focus: (f32, f32),
    pub frame: Frame,
}

impl Renderer {
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            font: Typeface::new()?,
            ring: typeface::ring(),
            cues: Vec::new(),
            layouts: HashMap::new(),
            focus: (0.5, 0.51),
            frame: Frame::default(),
        })
    }
    pub fn reset(&mut self, lyrics: &Lyrics, focus: (f32, f32)) {
        self.focus = focus;
        self.layouts.clear();
        self.cues = scene::schedule(lyrics, focus);
    }
    pub fn render(
        &mut self,
        lyrics: &Lyrics,
        translation: bool,
        ms: u64,
        w: i32,
        h: i32,
        moved: Option<f32>,
    ) {
        let screen = Bounds {
            x: 0,
            y: 0,
            right: w,
            bottom: h,
        };
        let (w, h) = (w as f32, h as f32);
        let mut sprites = Vec::new();
        if let Some(age) = moved.filter(|t| *t < 0.92) {
            let t = age / 0.92;
            let diameter = (21. + (1. - (1. - t).powi(2)) * 92.) * (h / 1000.).clamp(0.8, 1.45);
            let pulse = Pose {
                x: self.focus.0 * w,
                y: self.focus.1 * h,
                yaw: 0.,
                pitch: 0.,
                scale: 1.,
                alpha: (1. - t * t) * (1. - t) * 0.92,
            };
            sprites.push(Sprite::new(
                Plane::new(pulse, (w, h)),
                &self.ring,
                0.,
                0.,
                diameter / 128.,
                pulse.alpha,
                screen,
            ));
        }
        let end = self.cues.partition_point(|c| c.start <= ms);
        let mut active: Vec<_> = self.cues[end.saturating_sub(2)..end]
            .iter()
            .filter(|c| c.hide > ms)
            .collect();
        active.sort_by(|a, b| b.depth.total_cmp(&a.depth));
        if self.layouts.len() > 8 {
            self.layouts.retain(|i, _| active.iter().any(|c| c.line == *i));
        }
        for cue in active {
            let line = &lyrics.lines[cue.line];
            let layout = self
                .layouts
                .entry(cue.line)
                .or_insert_with(|| self.font.layout(cue, line, (w, h), translation));
            let pose = cue.pose(ms, self.focus, (w, h), layout.size, moved.filter(|&s| s < 0.51));
            let plane = Plane::new(pose, (w, h));
            for letter in &layout.letters {
                let Some((dx, dy, scale, opacity)) = cue.motion(letter.index, ms) else {
                    continue;
                };
                let g = &letter.glyph;
                let x = (letter.x + dx * g.w as f32) * pose.scale;
                let y = (letter.y + dy * g.h as f32) * pose.scale;
                if pose.alpha * opacity > 0.008 {
                    sprites.push(Sprite::new(
                        plane,
                        g,
                        x,
                        y,
                        pose.scale * scale,
                        pose.alpha * opacity,
                        screen,
                    ));
                }
            }
        }
        let b = sprites.iter().fold(Bounds::default(), |acc, s| acc.join(s.clip));
        self.frame.bounds = b;
        self.frame.data.clear();
        if b.empty() {
            return;
        }
        self.frame.data.resize(b.w() as usize * b.h() as usize, [0; 4]);
        for s in sprites {
            s.draw(&mut self.frame);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn perspective_round_trip() {
        let p = Plane::new(
            Pose {
                x: 600.,
                y: 280.,
                scale: 1.,
                alpha: 1.,
                yaw: 0.31,
                pitch: 0.18,
            },
            (1920., 1080.),
        );
        for (x, y) in [(-400., 130.), (0., 0.), (300., -65.)] {
            let (a, b) = p.project(x, y);
            let (u, v) = p.unproject(a, b);
            assert!((u - x).abs() < 0.001 && (v - y).abs() < 0.001);
        }
        assert!((p.project(-300., 0.).0 + p.project(300., 0.).0 - 1200.).abs() > 1.);
    }
    #[test]
    fn compositing_and_seek() {
        let lyrics = Lyrics {
            lines: crate::lyrics::parse_lrc("[00:01]桌面字幕检查\n[00:04]切换第二行"),
        };
        let mut r = Renderer::new().unwrap();
        r.reset(&lyrics, (0.5, 0.51));
        r.render(&lyrics, true, 0, 1280, 720, None);
        assert!(r.frame.bounds.empty());
        r.render(&lyrics, true, 2000, 1280, 720, None);
        let first = r.frame.data.clone();
        assert!(first.iter().any(|p| p[3] > 230));
        assert!(first.iter().all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]));
        let bounds = r.frame.bounds;
        r.frame.exclude(bounds);
        assert!(r.frame.bounds.empty());
        r.render(&lyrics, true, 4200, 1280, 720, None);
        r.render(&lyrics, true, 2000, 1280, 720, None);
        assert_eq!(first, r.frame.data);
    }
}
