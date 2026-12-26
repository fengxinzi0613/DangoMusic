//! 网易云音乐接口（Rust 版）——只做核心播放用到的那些：
//! 账号、我的歌单、推荐歌单、每日推荐、歌单详情、搜索、播放地址、歌词、扫码登录。

use aes::cipher::{BlockEncrypt, KeyInit};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::io::Read;
use crate::playback_lookup::{self, Attempt, Reply};

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36";
const PRESET_KEY: &str = "0CoJUm6Qyw8W8jud";
const IV: &str = "0102030405060708";
const PUB_EXP: &str = "010001";
const MODULUS: &str = "00e0b509f6259df8642dbc35662901477df22677ec152b5ff68ace615bb7b725152b3ab17a876aea8a5aa76d2e417629ec4ee341f56135fccf695280104e0312ecbda92557c93870114af6c9d05c4f7f0c3685b7a46bee255932575cce10b424d813cfe4875d3e82047b97ddef52741d546b8e289dc6935b3ece0462db0a22b8e7";
const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Track {
    pub id: i64,
    pub name: String,
    pub artists: String,
    pub album: String,
    pub cover: String,
    #[serde(default)]
    pub duration_ms: u64,
}

impl Track {
    pub fn duration_text(&self) -> String {
        fmt_ms(self.duration_ms)
    }
}

pub fn fmt_ms(ms: u64) -> String {
    let s = ms / 1000;
    format!("{:02}:{:02}", s / 60, s % 60)
}

#[derive(Clone, Debug, Default)]
pub struct Playlist {
    pub id: i64,
    pub name: String,
    pub count: i64,
    pub cover: String,
    pub owned: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Account {
    pub user_id: i64,
    pub nickname: String,
    pub avatar: String,
}

#[derive(Clone, Debug)]
pub struct SongUrl {
    pub url: String,
    pub trial: bool,
}

#[derive(Clone, Debug, Default)]
pub struct RawLyrics {
    pub lrc: String,
    pub yrc: Option<String>,
    pub tlyric: String,
}

// ---------------------------------------------------------------- 加密

fn aes_encrypt_block(cipher: &aes::Aes128, block: &mut [u8; 16]) {
    let b = aes::cipher::generic_array::GenericArray::from_mut_slice(block);
    cipher.encrypt_block(b);
}

fn pkcs7_pad(data: &[u8]) -> Vec<u8> {
    let pad = 16 - (data.len() % 16);
    let mut v = data.to_vec();
    v.extend(std::iter::repeat(pad as u8).take(pad));
    v
}

fn aes_cbc_b64(data: &str, key: &str) -> String {
    let cipher = aes::Aes128::new_from_slice(key.as_bytes()).unwrap();
    let padded = pkcs7_pad(data.as_bytes());
    let mut prev = [0u8; 16];
    prev.copy_from_slice(IV.as_bytes());
    let mut out = Vec::with_capacity(padded.len());
    for chunk in padded.chunks(16) {
        let mut block = [0u8; 16];
        for i in 0..16 {
            block[i] = chunk[i] ^ prev[i];
        }
        aes_encrypt_block(&cipher, &mut block);
        out.extend_from_slice(&block);
        prev = block;
    }
    base64::engine::general_purpose::STANDARD.encode(&out)
}

fn rsa_encrypt(sec_key: &str) -> String {
    use num_bigint::BigUint;
    let reversed: String = sec_key.chars().rev().collect();
    let m = BigUint::from_bytes_be(reversed.as_bytes());
    let e = BigUint::from(0x10001u32);
    let n = BigUint::parse_bytes(MODULUS.as_bytes(), 16).unwrap();
    let r = m.modpow(&e, &n).to_str_radix(16);
    format!("{:0>256}", r)
}

fn md5_hex(s: &str) -> String {
    use md5::Digest;
    let mut h = md5::Md5::new();
    h.update(s.as_bytes());
    let out = h.finalize();
    out.iter().map(|b| format!("{:02x}", b)).collect()
}

fn eapi_encode(path: &str, json_body: &str) -> String {
    let digest = md5_hex(&format!("nobody{}use{}md5forencrypt", path, json_body));
    let plain = format!("{}-36cd479b6b5-{}-36cd479b6b5-{}", path, json_body, digest);
    let cipher = aes::Aes128::new_from_slice(b"e82ckenh8dichen8").unwrap();
    let padded = pkcs7_pad(plain.as_bytes());
    let mut out = Vec::with_capacity(padded.len());
    for chunk in padded.chunks(16) {
        let mut block = [0u8; 16];
        block.copy_from_slice(chunk);
        aes_encrypt_block(&cipher, &mut block);
        out.extend_from_slice(&block);
    }
    out.iter().map(|b| format!("{:02X}", b)).collect()
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn num(v: &Value) -> Option<u64> {
    v.as_u64()
        .or_else(|| v.as_i64().map(|x| x.max(0) as u64))
        .or_else(|| v.as_f64().map(|f| f.max(0.0) as u64))
}

pub fn parse_track(v: &Value) -> Option<Track> {
    let id = match v.get("id")? {
        Value::Number(n) => n.as_i64()?,
        Value::String(s) => s.parse().ok()?,
        _ => return None,
    };
    let name = v.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let artists = v
        .get("ar")
        .or_else(|| v.get("artists"))
        .and_then(|a| a.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|a| a.get("name").and_then(|n| n.as_str()))
                .collect::<Vec<_>>()
                .join(" / ")
        })
        .unwrap_or_default();
    let album_obj = v.get("al").or_else(|| v.get("album"));
    let album = album_obj
        .and_then(|a| a.get("name").and_then(|n| n.as_str()))
        .unwrap_or("")
        .to_string();
    let cover = album_obj
        .and_then(|a| a.get("picUrl").and_then(|p| p.as_str()))
        .unwrap_or("")
        .to_string();
    let duration_ms = v
        .get("dt")
        .or_else(|| v.get("duration"))
        .and_then(num)
        .unwrap_or(0);
    Some(Track {
        id,
        name,
        artists,
        album,
        cover,
        duration_ms,
    })
}

fn parse_playlist(v: &Value, uid: i64) -> Option<Playlist> {
    let id = match v.get("id")? {
        Value::Number(n) => n.as_i64()?,
        Value::String(s) => s.parse().ok()?,
        _ => return None,
    };
    let name = v.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let count = v.get("trackCount").and_then(num).unwrap_or(0) as i64;
    let cover = v
        .get("coverImgUrl")
        .or_else(|| v.get("picUrl"))
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let owned = v
        .get("creator")
        .and_then(|c| c.get("userId"))
        .and_then(|u| u.as_i64())
        == Some(uid);
    Some(Playlist {
        id,
        name,
        count,
        cover,
        owned,
    })
}

// ---------------------------------------------------------------- 客户端

#[derive(Clone)]
pub struct Client {
    http: reqwest::blocking::Client,
    pub cookie: String,
}

impl Client {
    pub fn new(cookie: String) -> Self {
        let http = reqwest::blocking::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(8))
            .timeout(std::time::Duration::from_secs(25))
            .user_agent(UA)
            .build()
            .expect("http client");
        Client { http, cookie }
    }

    pub fn has_cookie(&self) -> bool {
        self.cookie.contains("MUSIC_U=")
    }

    fn cookie_header(&self) -> String {
        let c = self.cookie.trim();
        if c.is_empty() {
            "os=pc; appver=2.10.13".to_string()
        } else {
            format!("{}; os=pc; appver=2.10.13", c)
        }
    }

    fn csrf(&self) -> String {
        self.cookie
            .split(';')
            .map(|s| s.trim())
            .find(|s| s.starts_with("__csrf="))
            .and_then(|s| s.split_once('='))
            .map(|(_, v)| v.to_string())
            .unwrap_or_default()
    }

    fn get_json(&self, url: &str) -> Result<Value, String> {
        self.get_json_timed(url, None)
    }

    fn get_json_timed(&self, url: &str, timeout: Option<Duration>) -> Result<Value, String> {
        let mut request = self
            .http
            .get(url)
            .header("Referer", "https://music.163.com/")
            .header("Accept", "application/json")
            .header("Cookie", self.cookie_header());
        if let Some(timeout) = timeout {
            request = request.timeout(timeout);
        }
        let resp = request
            .send()
            .map_err(|e| format!("GET {}: {}", url, e))?;
        let status = resp.status();
        let text = resp.text().map_err(|e| format!("GET {} read: {}", url, e))?;
        if !status.is_success() {
            return Err(format!(
                "GET {} -> HTTP {}: {}",
                url,
                status,
                text.chars().take(200).collect::<String>()
            ));
        }
        serde_json::from_str(&text).map_err(|e| {
            format!(
                "GET {} bad JSON: {} :: {}",
                url,
                e,
                text.chars().take(200).collect::<String>()
            )
        })
    }

    fn download_request(&self, url: &str) -> reqwest::blocking::RequestBuilder {
        let mut req = self
            .http
            .get(url)
            .header("Referer", "https://music.163.com/")
            .header("Accept", "*/*");
        if reqwest::Url::parse(url).ok().is_some_and(|u| {
            u.scheme() == "https"
                && u.host_str()
                    .is_some_and(|h| h == "music.163.com" || h.ends_with(".music.163.com"))
        }) {
            req = req.header("Cookie", self.cookie_header());
        }
        req
    }

    /// 下载封面及既有兼容调用（自动跟随重定向）。
    pub fn download(&self, url: &str) -> Result<Vec<u8>, String> {
        let resp = self.download_request(url).send().map_err(|e| format!("下载 {} 失败: {}", url, e))?;
        let status = resp.status();
        if !status.is_success() {
            return Err(format!("下载 {} -> HTTP {}", url, status));
        }
        let bytes = resp.bytes().map_err(|e| format!("读取 {} 失败: {}", url, e))?;
        if bytes.len() > 128 * 1024 * 1024 {
            return Err("文件太大".to_string());
        }
        Ok(bytes.to_vec())
    }

    /// Audio requests are independently timed and check for cancellation between
    /// chunks. Do not write a partially downloaded file or report a private URL.
    pub fn download_audio(
        &self,
        url: &str,
        cancelled: impl Fn() -> bool,
    ) -> Result<Vec<u8>, String> {
        const MAX_BYTES: usize = 128 * 1024 * 1024;
        if cancelled() { return Err(playback_lookup::CANCELLED.into()); }
        let mut resp = self.download_request(url)
            .timeout(Duration::from_secs(25))
            .send()
            .map_err(|e| if e.is_timeout() {
                "音频连接超时，请重新播放".to_string()
            } else {
                "音频连接失败，请检查网络".to_string()
            })?;
        if !resp.status().is_success() {
            return Err(format!("音频加载失败（HTTP {}）", resp.status()));
        }
        if resp.content_length().is_some_and(|n| n > MAX_BYTES as u64) {
            return Err("音频文件太大".into());
        }
        let mut output = Vec::new();
        let mut buf = [0u8; 32 * 1024];
        loop {
            if cancelled() { return Err(playback_lookup::CANCELLED.into()); }
            let n = resp.read(&mut buf).map_err(|_| "读取音频失败或超时，请重新播放".to_string())?;
            if n == 0 { break; }
            if output.len().saturating_add(n) > MAX_BYTES {
                return Err("音频文件太大".into());
            }
            output.extend_from_slice(&buf[..n]);
        }
        if cancelled() { return Err(playback_lookup::CANCELLED.into()); }
        if output.is_empty() { return Err("服务器返回空音频".into()); }
        Ok(output)
    }

    fn weapi_raw(&self, url: &str, json_body: &str) -> Result<(Value, Vec<String>), String> {
        let mut rng = rand::thread_rng();
        use rand::Rng;
        let sec_key: String = (0..16)
            .map(|_| CHARS[rng.gen_range(0..CHARS.len())] as char)
            .collect();
        let params = aes_cbc_b64(&aes_cbc_b64(json_body, PRESET_KEY), &sec_key);
        let enc_sec = rsa_encrypt(&sec_key);
        let body = format!(
            "params={}&encSecKey={}",
            urlencoding::encode(&params),
            urlencoding::encode(&enc_sec)
        );
        let resp = self
            .http
            .post(url)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .header("Referer", "https://music.163.com/")
            .header("Cookie", self.cookie_header())
            .body(body)
            .send()
            .map_err(|e| format!("POST {}: {}", url, e))?;
        let status = resp.status();
        let set_cookies: Vec<String> = resp
            .headers()
            .get_all("set-cookie")
            .iter()
            .filter_map(|v| v.to_str().ok().map(|s| s.to_string()))
            .collect();
        let text = resp.text().map_err(|e| format!("POST {} read: {}", url, e))?;
        if !status.is_success() {
            return Err(format!("POST {} -> HTTP {}", url, status));
        }
        let v: Value = serde_json::from_str(&text).map_err(|e| {
            format!(
                "POST {} bad JSON: {} :: {}",
                url,
                e,
                text.chars().take(200).collect::<String>()
            )
        })?;
        Ok((v, set_cookies))
    }

    fn weapi(&self, url: &str, body: &Value) -> Result<(Value, Vec<String>), String> {
        self.weapi_raw(url, &serde_json::to_string(body).unwrap_or_else(|_| "{}".into()))
    }

    /// eapi（网易云客户端协议）：/api/... 路径，body 会补上 header。
    pub fn eapi(&self, path: &str, body: Value) -> Result<Value, String> {
        self.eapi_timed(path, body, None)
    }

    fn eapi_timed(&self, path: &str, mut body: Value, timeout: Option<Duration>) -> Result<Value, String> {
        let mut header = serde_json::Map::new();
        header.insert("os".into(), json!("pc"));
        header.insert("appver".into(), json!("2.10.13"));
        header.insert(
            "requestId".into(),
            json!(format!("{}_{}", now_ms(), rand::random::<u32>() % 1000)),
        );
        for part in self.cookie.split(';') {
            if let Some((k, v)) = part.split_once('=') {
                let k = k.trim();
                if matches!(k, "MUSIC_U" | "MUSIC_A" | "__csrf") {
                    header.insert(k.to_string(), json!(v.trim()));
                }
            }
        }
        if let Some(obj) = body.as_object_mut() {
            obj.insert("header".into(), Value::Object(header));
        }
        let json_body = serde_json::to_string(&body).map_err(|e| e.to_string())?;
        let encoded = eapi_encode(path, &json_body);
        let url = format!(
            "https://interface.music.163.com/eapi{}",
            path.strip_prefix("/api").unwrap_or(path)
        );
        let mut request = self
            .http
            .post(&url)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .header("Cookie", self.cookie_header())
            .header("User-Agent", "Mozilla/5.0")
            .header("Referer", "https://music.163.com/")
            .body(format!("params={}", urlencoding::encode(&encoded)));
        if let Some(timeout) = timeout {
            request = request.timeout(timeout);
        }
        let resp = request
            .send()
            .map_err(|e| format!("eapi {}: {}", path, e))?;
        let status = resp.status();
        let text = resp.text().map_err(|e| e.to_string())?;
        if !status.is_success() {
            return Err(format!("eapi {} -> HTTP {}", path, status));
        }
        serde_json::from_str(&text).map_err(|e| {
            format!(
                "eapi {} bad JSON: {} :: {}",
                path,
                e,
                text.chars().take(200).collect::<String>()
            )
        })
    }

    // ------------------------------------------------------------ 账号

    pub fn account(&self) -> Result<Account, String> {
        let v = self.get_json("https://music.163.com/api/nuser/account/get")?;
        let p = v.get("profile").filter(|x| x.is_object());
        let Some(p) = p else {
            return Err("未登录".to_string());
        };
        let user_id = p.get("userId").and_then(|x| x.as_i64()).unwrap_or(0);
        if user_id == 0 {
            return Err("未登录".to_string());
        }
        Ok(Account {
            user_id,
            nickname: p
                .get("nickname")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            avatar: p
                .get("avatarUrl")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
        })
    }

    // ------------------------------------------------------------ 歌单

    pub fn user_playlists(&self, uid: i64) -> Result<Vec<Playlist>, String> {
        let v = self.get_json(&format!(
            "https://music.163.com/api/user/playlist/?uid={}&limit=1000&offset=0",
            uid
        ))?;
        let mut out = Vec::new();
        if let Some(arr) = v.get("playlist").and_then(|x| x.as_array()) {
            for el in arr {
                if let Some(p) = parse_playlist(el, uid) {
                    out.push(p);
                }
            }
        }
        Ok(out)
    }

    pub fn recommend_playlists(&self) -> Result<Vec<Playlist>, String> {
        let v = self.get_json("https://music.163.com/api/personalized/playlist?limit=30")?;
        let mut out = Vec::new();
        if let Some(arr) = v.get("result").and_then(|x| x.as_array()) {
            for el in arr {
                if let Some(p) = parse_playlist(el, -1) {
                    out.push(p);
                }
            }
        }
        Ok(out)
    }

    pub fn playlist_tracks(&self, playlist_id: i64) -> Result<Vec<Track>, String> {
        let v = self.get_json(&format!(
            "https://music.163.com/api/v6/playlist/detail?id={}&n=200&s=0",
            playlist_id
        ))?;
        let pl = v.get("playlist").ok_or("歌单详情返回为空")?;
        let mut order: Vec<i64> = Vec::new();
        let mut known: std::collections::HashMap<i64, Track> = std::collections::HashMap::new();
        if let Some(arr) = pl.get("tracks").and_then(|x| x.as_array()) {
            for el in arr {
                if let Some(t) = parse_track(el) {
                    known.insert(t.id, t);
                }
            }
        }
        if let Some(arr) = pl.get("trackIds").and_then(|x| x.as_array()) {
            for el in arr {
                if let Some(id) = el.get("id").and_then(|x| x.as_i64()) {
                    order.push(id);
                }
            }
        }
        if order.is_empty() {
            order = known.keys().copied().collect();
            order.sort();
        }
        let missing: Vec<i64> = order
            .iter()
            .filter(|id| !known.contains_key(id))
            .copied()
            .collect();
        for chunk in missing.chunks(200) {
            let ids = chunk.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
            let url = format!(
                "https://music.163.com/api/song/detail?ids={}",
                urlencoding::encode(&format!("[{}]", ids))
            );
            if let Ok(res) = self.get_json(&url) {
                if let Some(arr) = res.get("songs").and_then(|x| x.as_array()) {
                    for el in arr {
                        if let Some(t) = parse_track(el) {
                            known.insert(t.id, t);
                        }
                    }
                }
            }
        }
        Ok(order.iter().filter_map(|id| known.get(id).cloned()).collect())
    }

    // ------------------------------------------------------------ 搜索

    pub fn search(&self, keyword: &str) -> Result<Vec<Track>, String> {
        let q = keyword.trim();
        if q.is_empty() {
            return Ok(vec![]);
        }
        let url = format!(
            "https://music.163.com/api/cloudsearch/pc?s={}&type=1&offset=0&limit=50",
            urlencoding::encode(q)
        );
        let last_err;
        match self.get_json(&url) {
            Ok(v) => {
                if let Some(arr) = v.pointer("/result/songs").and_then(|x| x.as_array()) {
                    let out: Vec<Track> = arr.iter().filter_map(parse_track).collect();
                    if !out.is_empty() {
                        return Ok(out);
                    }
                }
                last_err = format!("cloudsearch pc 无结果 code={:?}", v.get("code"));
            }
            Err(e) => last_err = e,
        }
        // 备用：weapi cloudsearch
        let body = json!({
            "s": q, "type": 1, "offset": 0, "limit": 50, "total": true
        });
        match self.weapi("https://music.163.com/weapi/cloudsearch/get/web", &body) {
            Ok((v, _)) => {
                if let Some(arr) = v.pointer("/result/songs").and_then(|x| x.as_array()) {
                    let out: Vec<Track> = arr.iter().filter_map(parse_track).collect();
                    if !out.is_empty() {
                        return Ok(out);
                    }
                }
                Err(format!("搜索无结果：{}", last_err))
            }
            Err(e) => Err(format!("{}；weapi: {}", last_err, e)),
        }
    }

    pub fn daily_songs(&self) -> Result<Vec<Track>, String> {
        if !self.has_cookie() {
            return Err("登录后才能看每日推荐".into());
        }
        let (v, _) = self.weapi(
            "https://music.163.com/weapi/v3/discovery/recommend/songs",
            &json!({ "csrf_token": self.csrf() }),
        )?;
        let arr = v
            .pointer("/data/dailySongs")
            .and_then(|x| x.as_array())
            .ok_or_else(|| format!("每日推荐返回异常 code={:?}", v.get("code")))?;
        Ok(arr.iter().filter_map(parse_track).collect())
    }

    // ------------------------------------------------------------ 播放地址

    pub fn song_url(&self, track: &Track) -> Result<SongUrl, String> {
        self.song_url_with_progress(track, || false, |_| {})
    }

    pub fn song_url_with_progress(
        &self,
        track: &Track,
        cancelled: impl Fn() -> bool,
        progress: impl FnMut(&'static str),
    ) -> Result<SongUrl, String> {
        playback_lookup::resolve(track.id, |attempt, timeout| {
            let id = track.id;
            match attempt {
                Attempt::High | Attempt::Standard => {
                    let body = json!({
                        "ids": format!("[{}]", id),
                        "level": attempt.quality().unwrap_or("standard"),
                        "encodeType": "mp3"
                    });
                    self.eapi_timed("/api/song/enhance/player/url/v1", body, Some(timeout)).map(Reply::Json)
                }
                Attempt::Legacy => {
                    let url = format!(
                        "https://music.163.com/api/song/enhance/player/url?ids={}&br=192000",
                        urlencoding::encode(&format!("[{}]", id))
                    );
                    self.get_json_timed(&url, Some(timeout)).map(Reply::Json)
                }
                Attempt::Outer => {
                    // Existing free-track redirect fallback only, not tried after
                    // an explicit login or permission denial.
                    let outer = format!("https://music.163.com/song/media/outer/url?id={}.mp3", id);
                    let resp = self.http.get(&outer)
                        .header("Referer", "https://music.163.com/")
                        .header("Cookie", self.cookie_header())
                        .timeout(timeout)
                        .send()
                        .map_err(|_| "备用地址请求失败".to_string())?;
                    if !resp.status().is_success() {
                        return Err("备用地址不可用".into());
                    }
                    let final_url = resp.url().to_string();
                    if final_url.contains("music.163.com") && final_url.contains("/song/media/") {
                        return Err("没有可用播放地址".into());
                    }
                    Ok(Reply::Direct(SongUrl { url: final_url, trial: false }))
                }
            }
        }, cancelled, progress)
    }

    // ------------------------------------------------------------ 歌词

    pub fn lyrics(&self, id: i64) -> Option<RawLyrics> {
        let mut raw = RawLyrics::default();
        for url in [
            format!("https://music.163.com/api/song/lyric/v1?id={id}&cp=false&lv=0&kv=0&tv=0&rv=0&yv=0&ytv=0&yrv=0"),
            format!("https://music.163.com/api/song/lyric?id={id}&lv=-1&kv=-1&tv=-1&yv=-1"),
        ] {
            let Ok(v) = self.get_json(&url) else { continue };
            let field = |k: &str| v.get(k)?.get("lyric")?.as_str()
                .filter(|s| !s.trim().is_empty()).map(str::to_owned);
            if raw.lrc.is_empty() { raw.lrc = field("lrc").unwrap_or_default(); }
            if raw.yrc.is_none() { raw.yrc = field("yrc"); }
            if raw.tlyric.is_empty() {
                raw.tlyric = field("ytlrc").or_else(|| field("tlyric")).unwrap_or_default();
            }
            if !raw.lrc.is_empty() || raw.yrc.is_some() { return Some(raw); }
        }
        None
    }

    // ------------------------------------------------------------ 扫码登录

    /// 申请二维码 key，返回 (unikey, 二维码内容 URL)
    pub fn qr_key(&self) -> Result<String, String> {
        let (v, _) = self.weapi_raw("https://music.163.com/weapi/login/qrcode/unikey", r#"{"type":1}"#)?;
        let unikey = v.get("unikey").and_then(|x| x.as_str()).unwrap_or("").to_string();
        if unikey.is_empty() {
            return Err(format!("拿二维码 key 失败：{}", v));
        }
        Ok(unikey)
    }

    /// 轮询扫码状态：返回 (code, cookie)
    pub fn qr_poll(&self, unikey: &str) -> Result<(i64, String), String> {
        let body = json!({ "key": unikey, "type": 1 });
        let (v, set_cookies) =
            self.weapi("https://music.163.com/weapi/login/qrcode/client/login", &body)?;
        let code = v.get("code").and_then(|x| x.as_i64()).unwrap_or(-1);
        let mut cookie = String::new();
        if code == 803 {
            let wanted = ["MUSIC_U", "__csrf", "MUSIC_A_T", "MUSIC_R_T", "NMTID"];
            let mut parts = Vec::new();
            for sc in &set_cookies {
                let kv = sc.split(';').next().unwrap_or("").trim();
                if let Some((name, _)) = kv.split_once('=') {
                    if wanted.contains(&name) && kv.len() > name.len() + 1 {
                        parts.push(kv.to_string());
                    }
                }
            }
            cookie = parts.join("; ");
        }
        Ok((code, cookie))
    }
}

#[cfg(test)]
mod playback_network_tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;
    use std::time::Instant;

    fn loopback_client() -> Client {
        Client {
            http: reqwest::blocking::Client::builder().no_proxy().build().unwrap(),
            cookie: String::new(),
        }
    }

    #[test]
    fn playback_specific_timeout_bounds_a_slow_response() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
            let mut request = [0; 2048];
            let _ = socket.read(&mut request);
            thread::sleep(Duration::from_millis(400));
            let _ = socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}");
        });
        let start = Instant::now();
        let result = loopback_client().get_json_timed(&format!("http://{addr}/synthetic"), Some(Duration::from_millis(100)));
        let elapsed = start.elapsed();
        server.join().unwrap();
        assert!(result.is_err());
        assert!(elapsed < Duration::from_secs(2), "{elapsed:?}");
    }

    #[test]
    fn audio_download_respects_cancel_and_reads_only_complete_body() {
        let client = loopback_client();
        let result = client.download_audio("http://127.0.0.1:1/never-requested", || true);
        assert_eq!(result.unwrap_err(), playback_lookup::CANCELLED);

        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
            let mut request = [0; 2048];
            let _ = socket.read(&mut request);
            let _ = socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nTEST");
        });
        let bytes = client.download_audio(&format!("http://{addr}/synthetic"), || false).unwrap();
        server.join().unwrap();
        assert_eq!(bytes, b"TEST");
    }
}
