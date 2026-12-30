//! What is playing, and which cover belongs to it. Plain logic, no Windows calls.
use crate::sources::Source;
use std::sync::{Arc, OnceLock};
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

impl Picture { pub fn new(side: u32, pixels: Vec<u8>) -> Self { Self { hash: hash(&pixels), side, pixels } } }

/// Tells two pictures apart.
pub fn hash(all: &[u8]) -> u64 { all.iter().fold(0xcbf29ce484222325, |h, &b| (h ^ b as u64).wrapping_mul(0x100000001b3)) }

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

/// What comes after the last song.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Repeat { Off, All, One }

impl Repeat { pub fn next(self) -> Self { match self { Self::Off => Self::All, Self::All => Self::One, Self::One => Self::Off } } }

/// Where a song is, in milliseconds. Music apps say that every few seconds at most.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Time {
    pub at: u64,
    pub all: u64,
    /// When it was there, since 1970.
    pub since: u64,
    /// 1: as fast as it was recorded.
    pub rate: f32,
    pub can_jump: bool,
}

impl Time {
    pub fn now(&self, playing: bool, now: u64) -> u64 {
        let gone = if playing { (now.saturating_sub(self.since) as f64 * self.rate as f64) as u64 } else { 0 };
        (self.at + gone).min(self.all)
    }

    pub fn jumped(self, at: u64, now: u64) -> Self { Self { at: at.min(self.all), since: now, ..self } }
    /// It is stopped, or goes on.
    pub fn stopped(self, was_playing: bool, now: u64) -> Self { self.jumped(self.now(was_playing, now), now) }
}

#[derive(Clone, PartialEq)]
pub struct Song {
    pub key: Key,
    pub cover: Cover,
    /// Of the app it comes from. Only looked up while somebody can see it.
    pub icon: Cover,
    pub playing: bool,
    pub can_previous: bool,
    pub can_toggle: bool,
    pub can_next: bool,
    /// None: the app does not offer it. The same goes for the next two.
    pub shuffle: Option<bool>,
    pub repeat: Option<Repeat>,
    pub time: Option<Time>,
    /// What else plays or is paused.
    pub others: Vec<Source>,
}

/// Stands in when nothing plays, so there is always something to look at in the settings.
pub fn sample() -> Song {
    static PHOTO: OnceLock<Cover> = OnceLock::new();
    let cover = PHOTO.get_or_init(|| crate::picture::cover(include_bytes!("../photos/cover.jpg")).map_or(Cover::Missing, |p| Cover::Ready(Arc::new(p)))).clone();
    let key = Key { title: "Your song".into(), artist: "Artist".into(), ..Default::default() };
    Song { key, cover, icon: Cover::Missing, playing: true, can_previous: true, can_toggle: true, can_next: true, shuffle: None, repeat: None, time: None, others: vec![] }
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

/// A new song does not start further in than this. Until the app says something new, that is the time of the last one.
const BEGINNING: u64 = 3000;

/// Makes one steady time out of what the app says. Some only say it when something happens, and some still say the time of
/// the last song when the next one has begun.
#[derive(Default)]
pub struct TimeGate { key: Key, stamp: u64, playing: bool, base: Option<Time> }

impl TimeGate {
    pub fn judge(&mut self, key: &Key, read: Option<Time>, playing: bool, now: u64) -> Option<Time> {
        let Some(read) = read else { self.base = None; return None };
        let fresh = std::mem::replace(&mut self.stamp, read.since) != read.since;
        let other = *key != self.key;
        if other { self.key = key.clone(); }
        let was = std::mem::replace(&mut self.playing, playing);
        let new = match self.base {
            Some(_) if other && (!fresh || read.at > BEGINNING) => read.jumped(0, now),
            Some(old) if !fresh => Time { all: read.all, rate: read.rate, can_jump: read.can_jump, ..if was == playing { old } else { old.stopped(was, now) } },
            _ => read,
        };
        self.base = Some(new);
        self.base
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

    #[test]
    fn time_goes_on_between_two_reports() {
        let t = Time { at: 1000, all: 5000, since: 10_000, rate: 2.0, can_jump: true };
        assert_eq!((t.now(true, 11_000), t.now(false, 11_000), t.now(true, 90_000)), (3000, 1000, 5000));
        assert_eq!(t.stopped(true, 11_000).now(false, 90_000), 3000);
    }

    #[test]
    fn an_app_may_say_nothing_new_when_it_is_paused() {
        let (mut g, one) = (TimeGate::default(), key("one", "A"));
        let said = Some(Time { at: 0, all: 60_000, since: 1000, rate: 1.0, can_jump: true });
        g.judge(&one, said, true, 1000);
        assert_eq!(g.judge(&one, said, false, 11_000).unwrap().now(false, 50_000), 10_000);
        assert_eq!(g.judge(&one, said, true, 50_000).unwrap().now(true, 51_000), 11_000);
    }

    #[test]
    fn a_new_song_begins_at_the_beginning() {
        let mut g = TimeGate::default();
        let said = |at, since| Some(Time { at, all: 60_000, since, rate: 1.0, can_jump: true });
        assert_eq!(g.judge(&key("one", "A"), said(40_000, 1000), true, 1000).unwrap().at, 40_000, "the player was opened in the middle");
        let two = key("two", "A");
        assert_eq!(g.judge(&two, said(40_000, 1000), true, 2000).unwrap().now(true, 2000), 0, "still the time of the old one");
        assert_eq!(g.judge(&two, said(100, 2050), true, 2100).unwrap().at, 100);
        assert_eq!(g.judge(&two, said(30_000, 9000), true, 9000).unwrap().at, 30_000, "somebody jumped");
        assert_eq!(g.judge(&two, None, true, 9000), None);
    }

    /// Some clear the cover before they send it again.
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
