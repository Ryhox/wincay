//! Several apps can play something at the same time. This decides which of them the music card shows. Plain logic, no
//! Windows calls: `media.rs` asks Windows.
use crate::song::{Cover, hash};
use std::time::Duration;

/// Tells the sources apart. Windows makes new objects for all of them whenever one comes or goes, so what is left is the
/// app, and its place among the sources of the same app.
pub type Id = u64;

/// If an app gets one more or one less, all of its sources get new ids: nobody can say which one is gone.
pub fn ids(apps: &[&str]) -> Vec<Id> {
    let same = |all: &[&str], app: &str| all.iter().filter(|a| **a == app).count();
    apps.iter().enumerate().map(|(n, app)| hash(format!("{app}\n{}\n{}", same(&apps[..n], app), same(apps, app)).as_bytes())).collect()
}

/// One that the card does not show right now.
#[derive(Clone, PartialEq)]
pub struct Source { pub id: Id, pub title: String, pub playing: bool,
    /// Of the app.
    pub icon: Cover }

/// Every source, and whether it plays. And the one Windows calls the current one.
pub struct Scene { pub all: Vec<(Id, bool)>, pub current: Option<Id> }

impl Scene { fn plays(&self, id: Option<Id>) -> bool { id.is_some_and(|id| self.all.contains(&(id, true))) } }

/// Music apps report "paused" between two songs as well. Only after a longer pause it counts as started again.
const BREAK: Duration = Duration::from_secs(10);

struct Pick { id: Id,
    /// What Windows would have shown, and since when that one is silent. Without a time it plays.
    instead: Option<Id>, silent: Option<Duration> }

/// The card shows what Windows calls the current source, unless the user has picked another one. That one stays until it is
/// gone, or until something else is started.
#[derive(Default)]
pub struct Choice(Option<Pick>);

impl Choice {
    pub fn pick(&mut self, id: Id, s: &Scene, now: Duration) {
        // One that is silent already has been for as long as it takes.
        self.0 = (s.current != Some(id)).then(|| Pick { id, instead: s.current, silent: (!s.plays(s.current)).then(|| now.saturating_sub(BREAK)) });
    }

    pub fn shown(&mut self, s: &Scene, now: Duration) -> Option<Id> {
        let current = s.current;
        let Some(p) = &mut self.0 else { return current };
        let started = current != Some(p.id) && s.plays(current) && (current != p.instead || p.silent.is_some_and(|t| now >= t + BREAK));
        if started || !s.all.iter().any(|a| a.0 == p.id) { self.0 = None; return current }
        if s.plays(p.instead) { p.silent = None; } else { p.silent.get_or_insert(now); }
        Some(p.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MUSIC: Id = 1;
    const VIDEO: Id = 2;
    const GAME: Id = 3;
    const S: fn(u64) -> Duration = Duration::from_secs;
    fn at(all: &[(Id, bool)], current: Id) -> Scene { Scene { all: all.into(), current: Some(current) } }

    /// Picks the video at 100 s while the music is the current one, then plays these steps: time, who plays, current one.
    fn after(music: bool, steps: &[(u64, &[Id], Id)]) -> Vec<Id> {
        let scene = |on: &[Id], current| at(&[MUSIC, VIDEO, GAME].map(|id| (id, on.contains(&id))), current);
        let mut c = Choice::default();
        let on: &[Id] = if music { &[MUSIC, VIDEO] } else { &[] };
        assert_eq!(c.shown(&scene(on, MUSIC), S(99)), Some(MUSIC));
        c.pick(VIDEO, &scene(on, MUSIC), S(100));
        steps.iter().map(|(t, on, current)| c.shown(&scene(on, *current), S(*t)).unwrap()).collect()
    }

    #[test]
    fn it_follows_windows_until_somebody_picks() {
        let mut c = Choice::default();
        assert_eq!(c.shown(&Scene { all: vec![], current: None }, S(0)), None);
        assert_eq!(c.shown(&at(&[(MUSIC, true), (VIDEO, true)], VIDEO), S(1)), Some(VIDEO));
        assert_eq!(c.shown(&at(&[(MUSIC, true), (VIDEO, false)], MUSIC), S(2)), Some(MUSIC));
    }

    #[test]
    fn a_picked_one_stays() {
        // Also while the music goes on with its next song, for which it stops for a moment.
        assert_eq!(after(true, &[(100, &[MUSIC, VIDEO], MUSIC), (150, &[VIDEO], VIDEO), (151, &[MUSIC, VIDEO], MUSIC), (300, &[MUSIC, VIDEO], MUSIC)]), [VIDEO; 4]);
        // Also when the user starts and stops it.
        assert_eq!(after(true, &[(100, &[MUSIC], MUSIC), (110, &[MUSIC, VIDEO], VIDEO), (120, &[MUSIC], MUSIC)]), [VIDEO; 3]);
        assert_eq!(after(false, &[(100, &[], MUSIC), (200, &[], GAME)]), [VIDEO; 2], "nothing was started");
    }

    #[test]
    fn whatever_is_started_later_wins() {
        assert_eq!(after(true, &[(100, &[MUSIC, VIDEO], MUSIC), (110, &[MUSIC, VIDEO, GAME], GAME), (120, &[MUSIC, VIDEO], MUSIC)]), [VIDEO, GAME, MUSIC]);
        assert_eq!(after(true, &[(110, &[VIDEO], VIDEO), (130, &[MUSIC, VIDEO], MUSIC)]), [VIDEO, MUSIC], "the music was off for a while");
        assert_eq!(after(false, &[(100, &[], MUSIC), (101, &[MUSIC], MUSIC)]), [VIDEO, MUSIC]);
    }

    #[test]
    fn one_that_is_gone_is_not_kept() {
        let mut c = Choice::default();
        c.pick(VIDEO, &at(&[(MUSIC, true), (VIDEO, true)], MUSIC), S(1));
        assert_eq!(c.shown(&at(&[(MUSIC, true)], MUSIC), S(2)), Some(MUSIC));
        assert_eq!(c.shown(&at(&[(MUSIC, true), (VIDEO, true)], MUSIC), S(3)), Some(MUSIC), "it does not come back by itself");
        c.pick(VIDEO, &at(&[(MUSIC, true), (VIDEO, true)], MUSIC), S(4));
        c.pick(MUSIC, &at(&[(MUSIC, true), (VIDEO, true)], MUSIC), S(5));
        assert_eq!(c.shown(&at(&[(MUSIC, false), (VIDEO, true)], VIDEO), S(6)), Some(VIDEO), "whoever picks the current one follows Windows again");
    }

    #[test]
    fn sources_of_the_same_app_are_told_apart() {
        let two = ids(&["music", "browser", "browser"]);
        assert!(two[0] != two[1] && two[1] != two[2]);
        assert_eq!(ids(&["browser", "music", "browser"]), [two[1], two[0], two[2]], "their order does not matter");
        let one = ids(&["music", "browser"]);
        assert_eq!(one[0], two[0]);
        assert!(!two.contains(&one[1]));
    }
}
