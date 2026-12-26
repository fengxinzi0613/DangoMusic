use crate::netease::Track;
use rand::{seq::SliceRandom, Rng};
use serde::{Deserialize, Serialize};

#[derive(Debug, Copy, Clone, PartialEq, Default, Serialize, Deserialize)]
pub enum Mode {
    #[default]
    Loop,
    One,
    Shuffle,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Loop => "列表循环",
            Self::One => "单曲循环",
            Self::Shuffle => "随机播放",
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            Self::Loop => Self::One,
            Self::One => Self::Shuffle,
            Self::Shuffle => Self::Loop,
        }
    }
}

#[derive(Default)]
pub struct Queue {
    pub tracks: Vec<Track>,
    pub pos: usize,
    upcoming: Vec<usize>,
    history: Vec<usize>,
}

impl Queue {
    /// Choose a starting row for the explicit "Play all" action.
    /// Selecting an individual row still goes through select unchanged.
    pub fn play_all_start(count: usize, mode: Mode) -> Option<usize> {
        Self::play_all_start_with_rng(count, mode, &mut rand::thread_rng())
    }

    fn play_all_start_with_rng<R: Rng + ?Sized>(
        count: usize,
        mode: Mode,
        rng: &mut R,
    ) -> Option<usize> {
        if count == 0 {
            None
        } else if mode == Mode::Shuffle && count > 1 {
            Some(rng.gen_range(0..count))
        } else {
            Some(0)
        }
    }

    pub fn reset_order(&mut self) {
        self.upcoming.clear();
        self.history.clear();
    }

    pub fn select(&mut self, i: usize) {
        self.pos = i;
        self.reset_order();
    }

    pub fn advance(&mut self, mode: Mode, auto: bool) -> Option<usize> {
        let n = self.tracks.len();
        if n == 0 {
            return None;
        }
        if n > 1 && mode == Mode::Shuffle {
            if self.upcoming.is_empty() {
                self.upcoming = (0..n).filter(|&i| i != self.pos).collect();
                self.upcoming.shuffle(&mut rand::thread_rng());
            }
            self.history.push(self.pos);
            if self.history.len() > 2 * n {
                self.history.drain(..n);
            }
            self.pos = self.upcoming.pop()?;
        } else if mode != Mode::One || !auto {
            self.pos = (self.pos + 1) % n;
        }
        Some(self.pos)
    }

    pub fn previous(&mut self, mode: Mode) -> Option<usize> {
        let n = self.tracks.len();
        if n == 0 {
            return None;
        }
        if mode == Mode::Shuffle {
            if let Some(prev) = self.history.pop() {
                self.upcoming.push(self.pos);
                self.pos = prev;
                return Some(prev);
            }
            self.reset_order();
        }
        self.pos = (self.pos + n - 1) % n;
        Some(self.pos)
    }

    /// 是否需要切换音频。删除当前项之前的歌曲时继续原曲。
    pub fn remove(&mut self, i: usize) -> bool {
        if i >= self.tracks.len() {
            return false;
        }
        self.tracks.remove(i);
        let current = i == self.pos;
        if i < self.pos {
            self.pos -= 1;
        }
        if self.pos >= self.tracks.len() {
            self.pos = 0;
        }
        self.reset_order();
        current
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn queue() -> Queue {
        Queue {
            tracks: vec![Track::default(); 4],
            ..Default::default()
        }
    }

    #[test]
    fn repeat_only_on_auto() {
        let mut q = queue();
        assert_eq!(q.advance(Mode::One, true), Some(0));
        assert_eq!(q.advance(Mode::One, false), Some(1));
        q.select(3);
        assert_eq!(q.advance(Mode::Loop, true), Some(0));
        assert_eq!(q.previous(Mode::Loop), Some(3));
    }

    #[test]
    fn play_all_starts_at_random_row_only_in_shuffle() {
        use rand::{rngs::StdRng, SeedableRng};

        let mut rng = StdRng::seed_from_u64(2026);
        for mode in [Mode::Loop, Mode::One, Mode::Shuffle] {
            assert_eq!(Queue::play_all_start_with_rng(0, mode, &mut rng), None);
            assert_eq!(Queue::play_all_start_with_rng(1, mode, &mut rng), Some(0));
        }
        for mode in [Mode::Loop, Mode::One] {
            assert_eq!(Queue::play_all_start_with_rng(4, mode, &mut rng), Some(0));
        }
        // Fixed seed; prove each row (not just row zero) is a valid starting point.
        let mut sampled = std::collections::BTreeSet::new();
        for _ in 0..128 {
            sampled.insert(Queue::play_all_start_with_rng(4, Mode::Shuffle, &mut rng).unwrap());
        }
        assert_eq!(sampled.into_iter().collect::<Vec<_>>(), vec![0, 1, 2, 3]);
    }

    #[test]
    fn shuffle_from_nonzero_start_visits_all_and_preserves_real_history() {
        let mut q = queue();
        // Same select path used by both Play all and manual clicks.
        q.select(2);
        assert_eq!(q.pos, 2);
        assert!(q.history.is_empty());
        let mut seen = vec![q.pos];
        for _ in 0..3 {
            seen.push(q.advance(Mode::Shuffle, true).unwrap());
        }
        assert_eq!(q.previous(Mode::Shuffle), Some(seen[2]));
        assert_eq!(q.advance(Mode::Shuffle, false), Some(seen[3]));
        seen.sort();
        assert_eq!(seen, vec![0, 1, 2, 3]);

        // A fresh explicit selection starts a new shuffle cycle.
        q.select(1);
        assert_eq!(q.pos, 1);
        assert!(q.upcoming.is_empty() && q.history.is_empty());
        assert_ne!(q.advance(Mode::Shuffle, true), Some(1));
    }

    #[test]
    fn shuffle_with_history() {
        let mut q = queue();
        let mut seen = vec![0];
        for _ in 0..3 {
            seen.push(q.advance(Mode::Shuffle, true).unwrap());
        }
        assert_eq!(q.previous(Mode::Shuffle), Some(seen[2]));
        assert_eq!(q.advance(Mode::Shuffle, false), Some(seen[3]));
        seen.sort();
        assert_eq!(seen, vec![0, 1, 2, 3]);
    }

    #[test]
    fn remove_before_and_during() {
        let mut q = queue();
        q.select(2);
        assert!(!q.remove(0));
        assert_eq!(q.pos, 1);
        assert!(q.remove(1));
        assert_eq!(q.pos, 1);
        assert!(q.remove(1));
        assert_eq!(q.pos, 0);
        assert!(q.remove(0));
        assert!(q.advance(Mode::Shuffle, true).is_none());
    }
}
