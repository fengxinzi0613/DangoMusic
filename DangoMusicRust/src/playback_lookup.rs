//! Playback address resolution: bounded attempts, cancellation, no sensitive URL logs.
use crate::netease::SongUrl;
use serde_json::Value;
use std::time::{Duration, Instant};

pub const LOOKUP_LIMIT: Duration = Duration::from_secs(15);
pub const CANCELLED: &str = "已取消音频加载";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attempt {
    High,
    Standard,
    Legacy,
    Outer,
}

impl Attempt {
    pub fn label(self) -> &'static str {
        match self {
            Self::High => "正在获取高音质地址",
            Self::Standard => "正在尝试标准音质",
            Self::Legacy => "正在尝试备用地址",
            Self::Outer => "正在尝试最后的备用地址",
        }
    }

    pub fn limit(self) -> Duration {
        Duration::from_secs(match self {
            Self::High => 5,
            Self::Standard => 4,
            Self::Legacy | Self::Outer => 3,
        })
    }

    pub fn quality(self) -> Option<&'static str> {
        match self {
            Self::High => Some("exhigh"),
            Self::Standard => Some("standard"),
            _ => None,
        }
    }
}

pub enum Reply {
    Json(Value),
    Direct(SongUrl),
}

fn remaining_timeout(deadline: Instant, cap: Duration) -> Option<Duration> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    (!remaining.is_zero()).then(|| remaining.min(cap))
}

fn authorized_row(id: i64, attempt: Attempt, v: &Value) -> Option<&Value> {
    let rows = v.get("data")?.as_array()?;
    rows.iter()
        .find(|r| r.get("id").and_then(Value::as_i64) == Some(id))
        .or_else(|| {
            // The older endpoint may omit an ID for its sole requested track.
            if attempt == Attempt::Legacy && rows.len() == 1 && rows[0].get("id").is_none() {
                rows.first()
            } else {
                None
            }
        })
}

fn song_from_row(row: &Value) -> Option<SongUrl> {
    let url = row.get("url").and_then(Value::as_str)?.trim();
    if url.is_empty() {
        return None;
    }
    let kind = row.get("type").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
    if !kind.is_empty() && !matches!(kind.as_str(), "mp3" | "ogg" | "vorbis" | "flac") {
        return None;
    }
    Some(SongUrl {
        url: url.to_owned(),
        trial: row.get("freeTrialInfo").is_some_and(Value::is_object),
    })
}

/// Keep quality priority and the existing free/preview distinctions. No new
/// provider or fallback mechanism is introduced. An explicit access denial
/// or expired login must not be routed around by trying another endpoint.
pub fn resolve(
    id: i64,
    mut call: impl FnMut(Attempt, Duration) -> Result<Reply, String>,
    cancelled: impl Fn() -> bool,
    mut progress: impl FnMut(&'static str),
) -> Result<SongUrl, String> {
    let deadline = Instant::now() + LOOKUP_LIMIT;
    let mut preview = None;
    let mut high_denied = false;
    for attempt in [Attempt::High, Attempt::Standard, Attempt::Legacy, Attempt::Outer] {
        if cancelled() {
            return Err(CANCELLED.into());
        }
        if attempt == Attempt::Legacy {
            if let Some(url) = preview.take() {
                return Ok(url);
            }
            if high_denied {
                return Err("高音质不可用，未取得账号可播放的标准音质，请重试".into());
            }
        }
        let Some(timeout) = remaining_timeout(deadline, attempt.limit()) else {
            break;
        };
        progress(attempt.label());
        let started = Instant::now();
        let reply = call(attempt, timeout);
        log::info!(
            "playback lookup: stage={attempt:?} elapsed_ms={} result={}",
            started.elapsed().as_millis(),
            if reply.is_ok() { "response" } else { "request_failed" }
        );
        if cancelled() {
            return Err(CANCELLED.into());
        }
        match reply {
            Ok(Reply::Direct(url)) => {
                return Ok(url);
            }
            Ok(Reply::Json(v)) => {
                let code = v.get("code").and_then(Value::as_i64).unwrap_or(-1);
                if matches!(code, 301 | 401) {
                    return Err("登录已过期，请重新登录".into());
                }
                if code == 403 {
                    if attempt == Attempt::High {
                        high_denied = true;
                        continue;
                    }
                    return preview.ok_or_else(|| "当前账号没有这首歌的播放权限".into());
                }
                if code != 200 {
                    continue;
                }
                let Some(row) = authorized_row(id, attempt, &v) else {
                    continue;
                };
                let row_code = row.get("code").and_then(Value::as_i64).unwrap_or(200);
                if matches!(row_code, 301 | 401) {
                    return Err("登录已过期，请重新登录".into());
                }
                if row_code == 403 {
                    if attempt == Attempt::High {
                        high_denied = true;
                        continue;
                    }
                    return preview.ok_or_else(|| "当前账号没有这首歌的播放权限".into());
                }
                if let Some(url) = song_from_row(row) {
                    if !url.trial {
                        return Ok(url);
                    }
                    if preview.is_none() {
                        preview = Some(url);
                    }
                    if attempt == Attempt::Legacy {
                        return Ok(preview.unwrap());
                    }
                }
            }
            // Do not expose request URLs or raw upstream responses to the UI/log.
            Err(_) => {}
        }
    }
    if cancelled() {
        return Err(CANCELLED.into());
    }
    preview.ok_or_else(|| "获取播放地址失败或超时（最多约 15 秒）。点击播放重试，或检查网络及歌曲播放权限。".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::Cell;

    fn row(trial: bool) -> Reply {
        Reply::Json(json!({
            "code":200, "data":[{"id":123, "url":"http://127.0.0.1/synthetic",
            "type":"mp3", "code":200, "freeTrialInfo":if trial {json!({})} else {Value::Null}}]
        }))
    }

    #[test]
    fn success_uses_high_quality_once() {
        let mut calls=vec![];
        let result=resolve(123, |attempt,timeout|{calls.push(attempt);assert!(timeout<=Duration::from_secs(5));Ok(row(false))},||false, |_|{}).unwrap();
        assert!(!result.trial);
        assert_eq!(calls,[Attempt::High]);
    }

    #[test]
    fn standard_full_takes_priority_over_high_preview() {
        let mut calls=vec![];
        let result=resolve(123, |attempt,_|{calls.push(attempt);Ok(row(attempt==Attempt::High))},||false, |_|{}).unwrap();
        assert!(!result.trial);
        assert_eq!(calls,[Attempt::High,Attempt::Standard]);
    }

    #[test]
    fn preview_is_used_without_more_fallbacks() {
        let mut calls=vec![];
        let result=resolve(123, |attempt,_|{calls.push(attempt);Ok(row(true))},||false, |_|{}).unwrap();
        assert!(result.trial);
        assert_eq!(calls,[Attempt::High,Attempt::Standard]);
    }

    #[test]
    fn expired_login_stops_and_quality_denial_only_checks_standard() {
        for (code, expected) in [(301, 1), (403, 2)] {
            let calls=Cell::new(0);
            assert!(resolve(123, |_,_|{calls.set(calls.get()+1);Ok(Reply::Json(json!({"code":code})))},||false, |_|{}).is_err());
            assert_eq!(calls.get(),expected);
        }
        let mut calls=vec![];
        let result=resolve(123, |attempt,_| {
            calls.push(attempt);
            if attempt==Attempt::High { Ok(Reply::Json(json!({"code":403}))) } else { Ok(row(false)) }
        }, ||false, |_|{}).unwrap();
        assert!(!result.trial);
        assert_eq!(calls,[Attempt::High,Attempt::Standard]);
    }

    #[test]
    fn cancelled_request_never_starts_another_attempt() {
        let calls=Cell::new(0);
        let result=resolve(123, |_,_|{calls.set(calls.get()+1);Err("mock timeout".into())},||calls.get()>0, |_|{});
        assert_eq!(calls.get(),1);
        assert_eq!(result.unwrap_err(),CANCELLED);
    }

    #[test]
    fn all_attempts_are_bounded_and_ui_gets_stages() {
        let mut limits=vec![];
        let mut stages=vec![];
        let result=resolve(123, |attempt,timeout|{assert!(timeout<=attempt.limit());limits.push(timeout);Err("mock timeout".into())},||false, |stage|stages.push(stage));
        assert!(result.is_err());
        assert_eq!(stages.len(),4);
        assert!(limits.into_iter().sum::<Duration>()<=LOOKUP_LIMIT);
        assert!(remaining_timeout(Instant::now(), Duration::from_secs(5)).is_none());
    }
}
