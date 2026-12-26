//! 只导出合成器自己的 BGRA 帧，既不截取用户桌面，也不读取音频。
use super::*;
use std::{
    io::Write,
    process::{Command, Stdio},
};

pub fn export() {
    const W: usize = 1440;
    const H: usize = 900;
    let source = preview_lyrics();
    let mut r = raster::Renderer::new().unwrap();
    r.reset(&source, (0.5, 0.51));
    let mut ff = Command::new("ffmpeg")
        .args([
            "-loglevel",
            "error",
            "-y",
            "-f",
            "rawvideo",
            "-pixel_format",
            "bgra",
            "-video_size",
            "1440x900",
            "-framerate",
            "30",
            "-i",
            "pipe:0",
            "-an",
            "-c:v",
            "libx264",
            "-threads",
            "4",
            "-crf",
            "15",
            "-preset",
            "veryfast",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
            "target/ui-check/spatial.mp4",
        ])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut sink = ff.stdin.take().unwrap();
    let mut bg = vec![0u8; W * H * 4];
    for y in 0..H {
        for x in 0..W {
            let (u, v) = (x as f32 / W as f32, y as f32 / H as f32);
            let rose = (-((u - 0.12).powi(2) * 8. + (v - 0.03).powi(2) * 7.)).exp();
            let teal = (-((u - 0.83).powi(2) * 5. + (v - 0.92).powi(2) * 7.)).exp();
            let blue = (-((u - 0.64).powi(2) * 6. + (v - 0.17).powi(2) * 4.)).exp();
            let j = (y * W + x) * 4;
            bg[j] = (27. + rose * 42. + teal * 48. + blue * 49.) as u8;
            bg[j + 1] = (15. + rose * 22. + teal * 54. + blue * 17.) as u8;
            bg[j + 2] = (12. + rose * 80. + teal * 8. + blue * 24.) as u8;
            bg[j + 3] = 255;
        }
    }
    let mut data = bg.clone();
    for i in 0..270 {
        let ms = i * 1000 / 30;
        if i == 111 {
            r.reset(&source, (0.62, 0.53));
        }
        let pulse = if i < 28 {
            Some(i as f32 / 30.)
        } else if (111..139).contains(&i) {
            Some((i - 111) as f32 / 30.)
        } else {
            None
        };
        r.render(&source, true, ms, W as i32, H as i32, pulse);
        data.copy_from_slice(&bg);
        let b = r.frame.bounds;
        for (j, p) in r.frame.data.iter().enumerate() {
            let x = b.x as usize + j % b.w() as usize;
            let y = b.y as usize + j / b.w() as usize;
            let k = (y * W + x) * 4;
            for c in 0..3 {
                data[k + c] = (p[c] as u16 + (255 - p[3] as u16) * bg[k + c] as u16 / 255).min(255) as u8;
            }
        }
        sink.write_all(&data).unwrap();
        if matches!(i, 51 | 73 | 115 | 204) {
            let rgba: Vec<_> = data
                .chunks_exact(4)
                .flat_map(|p| [p[2], p[1], p[0], 255])
                .collect();
            image::save_buffer(
                format!("target/ui-check/spatial-{i}.png"),
                &rgba,
                W as u32,
                H as u32,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
    }
    drop(sink);
    assert!(ff.wait().unwrap().success());
}
