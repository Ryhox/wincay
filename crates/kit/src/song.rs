//! What is playing, and which cover belongs to it. Plain logic, no Windows calls.
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Key {
    pub app: String,
    pub title: String,
    pub artist: String,
    pub album: String,
}

pub struct Picture {
    pub hash: u64,
    pub side: u32,
    /// Premultiplied BGRA.
    pub pixels: Vec<u8>,
}

#[derive(Clone)]
pub enum Cover {
    /// Not here yet: keep showing the old one for a moment.
    Waiting,
    Missing,
    Ready(Arc<Picture>),
}

impl PartialEq for Cover {
    fn eq(&self, o: &Self) -> bool {
        match (self, o) {
            (Cover::Ready(a), Cover::Ready(b)) => a.hash == b.hash,
            (Cover::Waiting, Cover::Waiting) | (Cover::Missing, Cover::Missing) => true,
            _ => false,
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct Song {
    pub key: Key,
    pub cover: Cover,
    pub playing: bool,
    pub can_previous: bool,
    pub can_toggle: bool,
    pub can_next: bool,
}

/// Stands in when nothing plays, so there is always something to look at in the settings.
pub fn sample() -> Song {
    const SIDE: i32 = 96;
    // A sun over a line, in flat colours.
    let pixels = (0..SIDE * SIDE).flat_map(|i| {
        let (x, y) = (i % SIDE - 48, i / SIDE - 44);
        let [r, g, b] = if y > 22 { [0x23, 0x4E, 0x57] } else if x * x + y * y < 26 * 26 { [0xF6, 0xE3, 0xBC] } else { [0xE0, 0x7A, 0x4F] };
        [b, g, r, 255]
    }).collect();
    let key = Key { title: "Your song".into(), artist: "Artist".into(), ..Default::default() };
    Song { key, cover: Cover::Ready(Arc::new(Picture { hash: 1, side: SIDE as u32, pixels })), playing: true, can_previous: true, can_toggle: true, can_next: true }
}

const MS: fn(u64) -> Duration = Duration::from_millis;
/// Players often send the cover after the text, without another event (MF-025), so read it again.
const REREAD: [u64; 4] = [250, 600, 700, 1500];
/// How long the old cover may stay before a neutral tile replaces it.
const PATIENCE: u64 = 600;
/// Until then, an unchanged cover with a different album is probably still the old song's.
const DISTRUST: u64 = 1500;

/// Decides whether a cover that was just read belongs to the current song.
#[derive(Default)]
pub struct CoverGate {
    key: Key,
    since: Duration,
    before: Option<(u64, String)>,
    shown: Option<Arc<Picture>>,
}

impl CoverGate {
    pub fn judge(&mut self, now: Duration, key: &Key, read: Option<Arc<Picture>>) -> Cover {
        if *key != self.key {
            // Keep the last cover that was really shown, also when songs are skipped quickly.
            if let Some(p) = self.shown.take() { self.before = Some((p.hash, self.key.album.clone())); }
            self.key = key.clone();
            self.since = now;
        }
        let age = now.saturating_sub(self.since);
        if let Some(p) = read {
            let stale = self.before.as_ref().is_some_and(|(hash, album)| *hash == p.hash && *album != key.album);
            if !stale || age >= MS(DISTRUST) {
                self.shown = Some(p.clone());
                return Cover::Ready(p);
            }
        }
        // A player may clear the cover for a moment while it sends the same song again.
        if let Some(p) = &self.shown { return Cover::Ready(p.clone()) }
        if age >= MS(PATIENCE) { Cover::Missing } else { Cover::Waiting }
    }

    /// When the cover should be read again, if ever.
    pub fn next_read(&self, now: Duration) -> Option<Duration> {
        REREAD.iter().map(|&ms| self.since + MS(ms)).find(|&at| at > now)
    }
}

/// Some players report "paused" for a moment between songs or on hover (MF-033).
#[derive(Default)]
pub struct PlayGate {
    playing: bool,
    paused_at: Option<Duration>,
}

impl PlayGate {
    pub const DELAY: Duration = Duration::from_millis(250);

    pub fn judge(&mut self, now: Duration, playing: bool) -> bool {
        if playing {
            (self.playing, self.paused_at) = (true, None);
        } else if self.playing && now >= *self.paused_at.get_or_insert(now) + Self::DELAY {
            (self.playing, self.paused_at) = (false, None);
        }
        self.playing
    }

    pub fn next_read(&self) -> Option<Duration> { self.paused_at.map(|t| t + Self::DELAY) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(title: &str, album: &str) -> Key { Key { app: "p".into(), title: title.into(), artist: "a".into(), album: album.into() } }
    fn pic(hash: u64) -> Option<Arc<Picture>> { Some(Arc::new(Picture { hash, side: 0, pixels: vec![] })) }
    fn hash(c: &Cover) -> Option<u64> { if let Cover::Ready(p) = c { Some(p.hash) } else { None } }

    /// MF-025: no cover from another song.
    #[test]
    fn old_cover_with_new_text_is_not_trusted() {
        let mut g = CoverGate::default();
        assert_eq!(hash(&g.judge(MS(0), &key("one", "A"), pic(1))), Some(1));
        let two = key("two", "B");
        assert!(g.judge(MS(5000), &two, pic(1)) == Cover::Waiting);
        assert!(g.judge(MS(5250), &two, pic(1)) == Cover::Waiting);
        assert_eq!(hash(&g.judge(MS(5700), &two, pic(2))), Some(2));
    }

    #[test]
    fn late_cover_shows_a_neutral_tile_first() {
        let mut g = CoverGate::default();
        g.judge(MS(0), &key("one", "A"), pic(1));
        let two = key("two", "B");
        assert!(g.judge(MS(1000), &two, None) == Cover::Waiting);
        assert!(g.judge(MS(1600), &two, None) == Cover::Missing);
        assert_eq!(hash(&g.judge(MS(4000), &two, pic(2))), Some(2));
    }

    #[test]
    fn same_album_may_share_a_cover_at_once() {
        let mut g = CoverGate::default();
        g.judge(MS(0), &key("one", "A"), pic(1));
        assert_eq!(hash(&g.judge(MS(1000), &key("two", "A"), pic(1))), Some(1));
    }

    #[test]
    fn different_albums_can_really_share_a_cover() {
        let mut g = CoverGate::default();
        g.judge(MS(0), &key("one", "A"), pic(1));
        let two = key("two", "B");
        g.judge(MS(1000), &two, pic(1));
        assert_eq!(hash(&g.judge(MS(2500), &two, pic(1))), Some(1));
    }

    #[test]
    fn skipping_fast_still_remembers_the_last_shown_cover() {
        let mut g = CoverGate::default();
        g.judge(MS(0), &key("one", "A"), pic(1));
        g.judge(MS(1000), &key("two", "B"), pic(1));
        assert!(g.judge(MS(1100), &key("three", "C"), pic(1)) == Cover::Waiting);
        assert_eq!(hash(&g.judge(MS(1200), &key("three", "C"), pic(3))), Some(3));
    }

    /// Firefox clears the cover before it sends it again.
    #[test]
    fn cover_that_vanishes_for_the_same_song_stays() {
        let mut g = CoverGate::default();
        g.judge(MS(0), &key("one", "A"), pic(1));
        assert_eq!(hash(&g.judge(MS(900), &key("one", "A"), None)), Some(1));
    }

    #[test]
    fn reading_again_ends() {
        let mut g = CoverGate::default();
        g.judge(MS(1000), &key("one", "A"), None);
        let (mut now, mut reads) = (MS(1000), 0);
        while let Some(at) = g.next_read(now) { now = at; reads += 1; }
        assert_eq!((reads, now), (4, MS(2500)));
    }

    #[test]
    fn short_pause_is_ignored_and_a_real_one_is_not() {
        let mut p = PlayGate::default();
        assert!(p.judge(MS(0), true));
        assert!(p.judge(MS(100), false));
        assert!(p.judge(MS(200), true));
        assert!(p.judge(MS(300), false));
        assert_eq!(p.next_read(), Some(MS(550)));
        assert!(!p.judge(MS(550), false));
        assert_eq!(p.next_read(), None);
    }
}
