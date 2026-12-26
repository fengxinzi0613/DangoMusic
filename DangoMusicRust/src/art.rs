//! 只为可见封面排队。缩放和解码放在后台，限制请求并发和纹理数量。
use eframe::egui::{ColorImage, Context, TextureHandle, TextureId, TextureOptions};
use std::collections::HashMap;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

type Key = (String, u32);

struct Entry {
    image: Option<TextureHandle>,
    last_used: Instant,
    retry: Option<Instant>,
}

pub struct Art {
    entries: HashMap<Key, Entry>,
    jobs: mpsc::SyncSender<Key>,
    results: mpsc::Receiver<(Key, Option<ColorImage>)>,
    pub logo: TextureHandle,
}

pub const LOGO: &[u8] = include_bytes!("../assets/dango.png");

fn decode(bytes: &[u8], size: u32) -> Option<ColorImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(6144);
    limits.max_image_height = Some(6144);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?.thumbnail(size, size).to_rgba8();
    Some(ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        &image,
    ))
}

fn fetch(client: &reqwest::blocking::Client, url: &str, size: u32) -> Option<ColorImage> {
    use std::io::Read;
    let mut url = reqwest::Url::parse(url).ok()?;
    let host = url.host_str()?;
    if host.ends_with(".music.126.net") || host.ends_with(".music.163.com") {
        url.set_scheme("https").ok()?;
        if url.query().is_none() {
            url.query_pairs_mut()
                .append_pair("param", &format!("{size}y{size}"));
        }
    }
    let resp = client
        .get(url)
        .header("Referer", "https://music.163.com/")
        .send()
        .ok()?
        .error_for_status()
        .ok()?;
    let mut buf = Vec::new();
    resp.take(8 * 1024 * 1024 + 1).read_to_end(&mut buf).ok()?;
    if buf.len() > 8 * 1024 * 1024 {
        return None;
    }
    decode(&buf, size)
}

impl Art {
    pub fn new(ctx: &Context) -> Self {
        let (jobs, rx) = mpsc::sync_channel::<Key>(20);
        let rx = Arc::new(Mutex::new(rx));
        let (tx, results) = mpsc::channel();
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .ok();
        for _ in 0..4 {
            let (rx, tx, ctx, client) = (rx.clone(), tx.clone(), ctx.clone(), client.clone());
            std::thread::spawn(move || loop {
                let job = rx.lock().unwrap().recv();
                let Ok(key) = job else { return };
                let data = client.as_ref().and_then(|c| fetch(c, &key.0, key.1));
                if tx.send((key, data)).is_err() {
                    return;
                }
                ctx.request_repaint();
            });
        }
        let logo = ctx.load_texture("dango", decode(LOGO, 64).unwrap(), TextureOptions::LINEAR);
        Self {
            jobs,
            results,
            entries: HashMap::new(),
            logo,
        }
    }

    pub fn update(&mut self, ctx: &Context) {
        let mut changed = false;
        while let Ok((key, data)) = self.results.try_recv() {
            changed = true;
            if let Some(e) = self.entries.get_mut(&key) {
                e.image = data.map(|img| ctx.load_texture("art", img, TextureOptions::LINEAR));
                if e.image.is_none() {
                    e.retry = Some(Instant::now() + Duration::from_secs(45));
                }
            }
        }
        if !changed {
            return;
        }
        // 小图、歌单、大图分开限额，避免浏览长列表挤掉正在播放的专辑封面。
        for (size, capacity) in [(96, 120), (320, 40), (640, 4)] {
            let mut used: Vec<_> = self
                .entries
                .iter()
                .filter(|(k, e)| k.1 == size && (e.image.is_some() || e.retry.is_some()))
                .map(|(k, e)| (e.last_used, k.clone()))
                .collect();
            if used.len() > capacity {
                used.sort_unstable();
                for (_, key) in &used[..used.len() - capacity] {
                    self.entries.remove(key);
                }
            }
        }
    }

    pub fn get(&mut self, url: &str, size: u32) -> Option<TextureId> {
        if url.is_empty() {
            return None;
        }
        let key = (url.to_owned(), size);
        let now = Instant::now();
        if let Some(e) = self.entries.get_mut(&key) {
            e.last_used = now;
            if !e.retry.is_some_and(|t| t <= now) {
                return e.image.as_ref().map(|tex| tex.id());
            }
        }
        if self.jobs.try_send(key.clone()).is_ok() {
            self.entries.insert(
                key,
                Entry {
                    last_used: now,
                    image: None,
                    retry: None,
                },
            );
        }
        None
    }
}
