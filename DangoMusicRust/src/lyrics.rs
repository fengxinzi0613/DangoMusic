//! 歌词解析：普通 LRC（[mm:ss.xx]）+ 网易云逐字 yrc，保留歌词中原有的括号和空格。

use crate::netease::RawLyrics;

#[derive(Clone, Debug, Default)]
pub struct Line {
    pub time_ms: u64,
    pub text: String,
    pub translation: Option<String>,
    pub words: Vec<Word>,
}

#[derive(Clone, Debug)]
pub struct Word {
    pub start: u64,
    pub duration: u64,
    // 在去掉时间标签的文本中的字符位置，供 egui 的多行排版使用。
    pub first: usize,
    pub end: usize,
}

impl Line {
    pub fn sung_chars(&self, ms: u64) -> f32 {
        if self.words.is_empty() {
            return self.text.chars().count() as f32;
        }
        let Some(i) = self.words.partition_point(|w| w.start <= ms).checked_sub(1) else {
            return 0.0;
        };
        let w = &self.words[i];
        let progress = ((ms - w.start) as f32 / w.duration.max(1) as f32).min(1.0);
        w.first as f32 + (w.end - w.first) as f32 * progress
    }
}

#[derive(Clone, Debug, Default)]
pub struct Lyrics {
    pub lines: Vec<Line>,
}

impl Lyrics {
    pub fn index_at(&self, ms: u64) -> Option<usize> {
        if self.lines.is_empty() {
            return None;
        }
        let i = self.lines.partition_point(|l| l.time_ms <= ms);
        if i == 0 {
            None
        } else {
            Some(i - 1)
        }
    }

    pub fn current(&self, ms: u64) -> Option<&Line> {
        self.index_at(ms).map(|i| &self.lines[i])
    }
}

fn parse_time_tag(tag: &str) -> Option<u64> {
    let (min, rest) = tag.split_once(':')?;
    let min: u64 = min.trim().parse().ok()?;
    let (sec, frac) = match rest.split_once('.') {
        Some((s, f)) => (s, Some(f)),
        None => match rest.split_once(':') {
            Some((s, f)) => (s, Some(f)),
            None => (rest, None),
        },
    };
    let sec: u64 = sec.trim().parse().ok()?;
    let ms = match frac {
        None => 0,
        Some(f) => {
            let d: String = f.chars().take(3).collect();
            let n: u64 = d.parse().unwrap_or(0);
            match d.len() {
                1 => n * 100,
                2 => n * 10,
                _ => n,
            }
        }
    };
    min.checked_mul(60_000)?
        .checked_add(sec.checked_mul(1000)?)?
        .checked_add(ms)
}

fn is_credit(text: &str) -> bool {
    const WORDS: &[&str] = &[
        "作词",
        "作曲",
        "编曲",
        "制作人",
        "制作",
        "混音",
        "母带",
        "和声",
        "吉他",
        "贝斯",
        "鼓",
        "弦乐",
        "录音",
        "监制",
        "出品",
        "发行",
        "统筹",
        "词",
        "曲",
        "OP",
        "SP",
        "Lyricist",
        "Lyrics by",
        "Composer",
        "Composed by",
        "Producer",
        "Produced by",
        "Arranger",
        "Arranged by",
    ];
    let t = text.trim_start();
    let Some(pos) = t.find([':', '：']) else {
        return false;
    };
    let head = t[..pos].trim();
    if head.is_empty() || head.chars().count() > 20 {
        return false;
    }
    let lower = head.to_lowercase();
    WORDS
        .iter()
        .any(|w| lower == w.to_lowercase() || lower.starts_with(&w.to_lowercase()))
}

/// 普通 LRC：一行可能有多个时间标签。
pub fn parse_lrc(text: &str) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    for raw in text.lines() {
        let mut rest = raw.trim().trim_start_matches('\u{feff}');
        let mut times: Vec<u64> = Vec::new();
        while let Some(stripped) = rest.strip_prefix('[') {
            let Some(end) = stripped.find(']') else { break };
            let tag = &stripped[..end];
            match parse_time_tag(tag) {
                Some(t) => {
                    times.push(t);
                    rest = stripped[end + 1..].trim_start();
                }
                None => break,
            }
        }
        if times.is_empty() {
            continue;
        }
        let lyric = rest.trim();
        if lyric.is_empty() || is_credit(lyric) {
            continue;
        }
        for t in times {
            out.push(Line {
                time_ms: t,
                text: lyric.to_string(),
                ..Line::default()
            });
        }
    }
    out.sort_by_key(|l| l.time_ms);
    out
}

fn timing(tag: &str) -> Option<(u64, u64)> {
    let mut p = tag.split(',');
    let start = p.next()?.parse().ok()?;
    let dur = p.next()?.parse().ok()?;
    p.next()?.parse::<i32>().ok()?;
    p.next().is_none().then_some((start, dur))
}

pub fn parse_yrc(text: &str) -> Vec<Line> {
    let mut out = Vec::new();
    for raw in text.lines() {
        let Some((header, mut rest)) = raw
            .trim()
            .trim_start_matches('\u{feff}')
            .strip_prefix('[')
            .and_then(|t| t.split_once(']'))
        else {
            continue;
        };
        let Some((start, len)) = header.split_once(',') else {
            continue;
        };
        let (Ok(start), Ok(_)) = (start.parse::<u64>(), len.parse::<u64>()) else {
            continue;
        };
        let mut lyric = String::new();
        let mut marks = Vec::new();
        let mut count = 0;
        while !rest.is_empty() {
            if let Some((tag, after)) = rest.strip_prefix('(').and_then(|s| s.split_once(')')) {
                if let Some((begin, dur)) = timing(tag) {
                    marks.push((begin, dur, count));
                    rest = after;
                    continue;
                }
            }
            let c = rest.chars().next().unwrap();
            if count != 0 || !c.is_whitespace() {
                lyric.push(c);
                count += 1;
            }
            rest = &rest[c.len_utf8()..];
        }
        let lyric = lyric.trim_end();
        if lyric.is_empty() || is_credit(lyric) || marks.is_empty() {
            continue;
        }
        let count = lyric.chars().count();
        let mut words = Vec::new();
        for (i, &(start, duration, first)) in marks.iter().enumerate() {
            let end = marks.get(i + 1).map_or(count, |m| m.2.min(count));
            if first < end {
                words.push(Word {
                    start,
                    duration,
                    first,
                    end,
                });
            }
        }
        if words.windows(2).any(|p| p[0].start > p[1].start) {
            words.clear();
        }
        out.push(Line {
            time_ms: start,
            text: lyric.to_owned(),
            words,
            translation: None,
        });
    }
    out.sort_by_key(|l| l.time_ms);
    out
}

// 先匹配时间差最小的翻译，避免密集短句共用同一条翻译。
fn merge_translation(lines: &mut [Line], trans: &[Line]) {
    let mut matches = vec![];
    for (i, line) in lines.iter().enumerate() {
        let pos = trans.partition_point(|t| t.time_ms < line.time_ms);
        for j in [pos.checked_sub(1), Some(pos)].into_iter().flatten() {
            let Some(t) = trans.get(j) else { continue };
            let diff = t.time_ms.abs_diff(line.time_ms);
            if diff <= 1500 {
                matches.push((diff, i, j));
            }
        }
    }
    let mut used = vec![false; trans.len()];
    let mut paired = vec![false; lines.len()];
    matches.sort_unstable();
    for (_, i, j) in matches {
        if used[j] || paired[i] {
            continue;
        }
        used[j] = true;
        paired[i] = true;
        let s = trans[j].text.trim();
        if s != "//" && s != lines[i].text && !s.is_empty() {
            lines[i].translation = Some(s.to_owned());
        }
    }
}

pub fn build(raw: &RawLyrics) -> Lyrics {
    let mut lines = raw.yrc.as_deref().map(parse_yrc).unwrap_or_default();
    if lines.is_empty()
        || lines
            .iter()
            .any(|line| line.words.iter().any(|w| w.duration > 15000))
    {
        let lrc = parse_lrc(&raw.lrc);
        if !lrc.is_empty() {
            lines = lrc;
        }
    }
    merge_translation(&mut lines, &parse_lrc(&raw.tlyric));
    Lyrics { lines }
}

pub fn adjusted(ms: u64, advance: i32) -> u64 {
    ms.saturating_add_signed(advance as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_timings_and_parentheses() {
        let lines = parse_yrc("[1000,1500](1000,300,0)甲(1500,1000,0)乙(注)");
        let l = &lines[0];
        assert_eq!(l.text, "甲乙(注)");
        assert_eq!(l.sung_chars(900), 0.0);
        assert_eq!(l.sung_chars(1150), 0.5);
        assert_eq!(l.sung_chars(1450), 1.0);
        assert_eq!(l.sung_chars(2000), 3.0);
        assert_eq!(l.sung_chars(2500), 5.0);
    }

    #[test]
    fn fallback_and_nearest_translation() {
        let l = build(&RawLyrics {
            yrc: Some("[0,1]无有效时间标记".into()),
            lrc: "[00:01.2][00:03:50]测试\n[00:01.45]第二行".into(),
            tlyric: "[00:01.450]line 2".into(),
        });
        assert_eq!(l.index_at(1199), None);
        assert_eq!(l.index_at(1200), Some(0));
        assert!(l.lines[0].translation.is_none());
        assert_eq!(l.lines[1].translation.as_deref(), Some("line 2"));
        assert_eq!(l.lines[2].time_ms, 3500);
        assert_eq!(l.index_at(3550), Some(2));
    }

    #[test]
    fn offset_and_bad_times() {
        assert_eq!(adjusted(200, -500), 0);
        assert_eq!(adjusted(5000, 100), 5100);
        assert!(parse_lrc("[18446744073709551615:20]overflow").is_empty());
    }
}
