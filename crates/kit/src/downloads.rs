//! The finished downloads that the card and the window above it show. Plain logic: the time always comes from outside,
//! in milliseconds since 1970.
use crate::clock::MINUTE;
use crate::loads::{Home, Loads};
use crate::song::Picture;
use crate::speeds::TRAIL;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

#[derive(Clone)]
pub struct File {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    pub at: u64,
    /// What Windows shows for files of this kind.
    pub icon: Option<Arc<Picture>>,
    /// The file itself in small, if it is a picture.
    pub photo: Option<Arc<Picture>>,
    /// How many files are in it, if it is a folder.
    pub folder: Option<u32>,
    pub whose: Whose,
}

/// Who has the file. Only what is on the card is on the card, the list always has all of them.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Whose {
    #[default]
    Card,
    /// Nobody any more. The user has looked at it on the card.
    Seen,
    /// The user is dragging it somewhere. If somebody has already told us where it is now, that place.
    Hand(Option<PathBuf>),
    /// The user has dropped it somewhere, at this time.
    User(u64),
}

/// What has become of a file that the user had in the hand.
#[derive(Clone, Debug, PartialEq)]
pub enum Landed {
    /// Nobody took it.
    Back,
    /// It was dropped, and the file is here now.
    At(PathBuf),
    /// It was moved to another drive, and nobody says where to.
    Away,
}

/// Tells files apart. The pictures follow from the rest.
impl PartialEq for File { fn eq(&self, o: &Self) -> bool { (&self.path, self.size, self.at) == (&o.path, o.size, o.at) } }

impl File {
    pub fn go_to(&mut self, to: PathBuf) { self.name = to.file_name().unwrap_or_default().to_string_lossy().into(); self.path = to; }
}

/// What happens to files.
pub enum News { New(File), Gone(PathBuf), Moved(PathBuf, PathBuf),
    /// Somebody has begun to write this one.
    Begun(PathBuf) }

/// What the user can do with them.
#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Open(PathBuf),
    /// Show it in its folder.
    Show(PathBuf),
    /// Take it off the list. The file stays where it is.
    Remove(PathBuf),
    Clear,
    /// Put the card away until there is something new.
    Hide,
    /// The user has looked at the card. Everything up to this time leaves it.
    Seen(u64),
    /// Open the folder itself.
    Folder,
    /// Go to the program that is loading it.
    Visit(Home),
}

/// What the card has to know.
#[derive(Clone, Default, PartialEq)]
pub struct Shown {
    /// The newest one, and how many there are besides it.
    pub first: Option<File>,
    pub more: usize,
    /// It has just arrived, at this time.
    pub news: Option<u64>,
    /// The user has not looked at it yet.
    pub fresh: bool,
    /// What is downloading right now, and when the last one of them began, if that has just happened.
    pub loads: Loads,
    pub begun: Option<u64>,
}

impl Shown {
    pub fn is_empty(&self) -> bool { self.first.is_none() && self.loads.all.is_empty() }
}

/// More than that nobody looks through here.
const MOST: usize = 30;
/// Later than that it is no news any more, for example after a game.
const NEWS: u64 = 5000;
/// For so long Windows may still tell us about a file that the user has dropped somewhere.
const ECHO: u64 = MINUTE;

#[derive(Default)]
pub struct Downloads {
    /// The newest one first.
    all: Vec<File>,
    looked: u64,
    loads: Loads,
    begun: u64,
    /// The user does not want to see what is running now.
    hidden: bool,
    /// Moved to another drive just now, and we have not heard yet where it is.
    away: Option<(File, u64)>,
}

impl Downloads {
    pub fn all(&self) -> &[File] { &self.all }
    /// There is nothing to show in the window above the card either.
    pub fn is_empty(&self) -> bool { self.all.is_empty() && self.loads.all.is_empty() }

    pub fn take(&mut self, n: News) {
        match n {
            News::New(f) if self.is_echo(&f) => {}
            News::New(f) => { self.all.retain(|o| o.path != f.path); self.all.insert(0, f); self.all.truncate(MOST); }
            News::Begun(_) => {}
            // Where a file is that the user has in the hand, we hear from whoever takes it.
            News::Gone(path) => self.all.retain(|f| f.path != path || matches!(f.whose, Whose::Hand(_))),
            News::Moved(old, new) => if let Some(f) = self.all.iter_mut().find(|f| f.path == old) { if let Whose::Hand(to) = &mut f.whose { *to = Some(new); } else { f.go_to(new); } }
        }
    }

    /// Nothing new, only what the user has just done with a file of ours.
    fn is_echo(&mut self, new: &File) -> bool {
        let same = |f: &File| (&f.name, f.size) == (&new.name, new.size);
        if let Some((mut f, at)) = self.away.take_if(|(f, at)| same(f) && new.at < *at + ECHO) {
            (f.path, f.whose) = (new.path.clone(), Whose::User(at));
            let place = self.all.iter().position(|o| o.at <= f.at).unwrap_or(self.all.len());
            self.all.insert(place, f);
            return true
        }
        self.all.iter_mut().filter(|f| same(f)).any(|f| match &mut f.whose { Whose::Card | Whose::Seen => false, Whose::Hand(to) => { *to = Some(new.path.clone()); true } Whose::User(at) => new.at < *at + ECHO })
    }

    /// The user takes this file off the card. It stays in the list.
    pub fn lift(&mut self, path: &Path) { if let Some(f) = self.all.iter_mut().find(|f| f.path == path) { f.whose = Whose::Hand(None); } }

    /// The user has let go of the file that was here.
    pub fn land(&mut self, path: &Path, how: Landed, now: u64) {
        let Some(i) = self.all.iter().position(|f| f.path == path && matches!(f.whose, Whose::Hand(_))) else { return };
        let f = &mut self.all[i];
        let Whose::Hand(told) = std::mem::replace(&mut f.whose, Whose::User(now)) else { return };
        match (how, told) {
            (Landed::Back, _) => f.whose = Whose::Card,
            (Landed::At(to), _) | (Landed::Away, Some(to)) => f.go_to(to),
            (Landed::Away, None) => self.away = Some((self.all.remove(i), now)),
        }
    }

    pub fn loads(&self) -> &Loads { &self.loads }
    pub fn set_loads(&mut self, new: Loads, now: u64) {
        // A browser gives the file another name on the way, so only more of them than before means a new one.
        if new.all.len() > self.loads.all.len() { self.hidden = false; if new.runs() { self.begun = now; } }
        self.hidden &= !new.all.is_empty();
        // Only what is new counts, because the same ones may be told again.
        let old = std::mem::take(&mut self.loads);
        let same = (&old.all, old.net, old.drive) == (&new.all, new.net, new.drive);
        let mut trail = if new.runs() { old.trail } else { vec![] };
        if !same && new.runs() { trail.push((new.net, new.drive)); }
        trail.drain(..trail.len().saturating_sub(TRAIL));
        self.loads = Loads { trail, ..new };
    }

    pub fn remove(&mut self, path: &Path) { self.all.retain(|f| f.path != path); }
    pub fn clear(&mut self) { self.all.clear(); }
    /// The user has wiped the card away, with everything on it.
    pub fn hide(&mut self) { self.all.retain(|f| f.whose != Whose::Card); self.hidden = true; }

    /// The user has looked at what was on the card up to this time. It goes from there and stays in the list.
    pub fn seen(&mut self, until: u64) { for f in self.all.iter_mut().filter(|f| f.whose == Whose::Card && f.at <= until) { f.whose = Whose::Seen; } }

    /// Forgets what is older than this many minutes. 0: nothing. In how many milliseconds the next one is due.
    pub fn tidy(&mut self, minutes: u32, now: u64) -> Option<u64> {
        if minutes == 0 { return None }
        let stay = minutes as u64 * MINUTE;
        self.all.retain(|f| f.at + stay > now);
        self.all.last().map(|f| f.at + stay - now)
    }

    /// The user has seen all of them.
    pub fn look(&mut self, now: u64) { self.looked = now; }

    pub fn shown(&self, now: u64) -> Shown {
        let mut on = self.all.iter().filter(|f| f.whose == Whose::Card);
        let first = on.next().cloned();
        let loads = if self.hidden { Loads::default() } else { self.loads.clone() };
        let new = first.as_ref().map(|f| f.at).filter(|at| *at > self.looked);
        Shown { more: on.count(), news: new.filter(|at| now < at + NEWS), fresh: new.is_some(), first, begun: Some(self.begun).filter(|at| loads.runs() && now < at + NEWS), loads }
    }
}

/// "3.4 MB". Counted like Windows does.
pub fn size(bytes: u64) -> String {
    let mut n = bytes as f64;
    for (i, unit) in ["bytes", "KB", "MB", "GB", "TB"].into_iter().enumerate() {
        if n < 999.5 || i == 4 { return if i > 1 && n < 9.95 { format!("{n:.1} {unit}") } else { format!("{n:.0} {unit}") } }
        n /= 1024.0;
    }
    String::new()
}

/// Made up, for pictures and the settings.
pub fn samples(now: u64) -> Downloads {
    let file = |name: &str, size, ago: u64| File { name: name.into(), path: PathBuf::from("C:\\Downloads").join(name), size, at: now - ago * MINUTE, icon: None, photo: None, folder: None, whose: Whose::Card };
    static PHOTO: OnceLock<Option<Arc<Picture>>> = OnceLock::new();
    let photo = PHOTO.get_or_init(|| crate::picture::small(include_bytes!("../photos/holiday.jpg")).ok().map(Arc::new)).clone();
    let mut all = vec![file("Holiday photo.png", 3_400_000, 0), file("Train ticket.pdf", 184_000, 2), file("Setup of a program with a long name 24.08.exe", 1_480_000_000, 7)];
    all[0].photo = photo;
    Downloads { all, looked: now, ..Downloads::default() }
}

/// Made up as well: a game whose size is known, and a file from a browser, which does not reserve it.
#[cfg(any(test, feature = "probe"))]
pub fn running() -> Loads {
    let load = |what: &str, program: &str, done: u64, total, speed| crate::loads::Load { what: Some(what.into()), program: program.into(), icon: None, done, total, speed, path: PathBuf::from(what), home: Some(Home { pid: 0, exe: PathBuf::new() }), paused: false };
    Loads { all: vec![load("Golf With Your Friends", "Game shop", 1_890_000_000, Some(4_605_000_000), 44_000_000), load("Holiday film.mp4", "Browser", 212_000_000, None, 6_400_000)], net: 50_400_000, drive: 96_000_000, trail: (0..42u64).map(|i| { let wave = |a: u64, b: u64| (i * a % 17).abs_diff(8) * b * 1_000_000; (26_000_000 + wave(3, 3) + i * 250_000, 40_000_000 + wave(5, 5) + wave(2, 3)) }).chain([(50_400_000, 96_000_000)]).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_put_away_comes_back_with_something_new() {
        let (mut d, all) = (Downloads::default(), running());
        let with = |n: usize| Loads { all: all.all[..n].to_vec(), ..Loads::default() };
        d.set_loads(with(1), 1000);
        d.hide();
        d.set_loads(Loads { net: 5, ..with(1) }, 2000);
        assert!(d.shown(2000).is_empty() && !d.loads().all.is_empty(), "it goes on, only the card is gone");
        d.set_loads(with(2), 3000);
        assert_eq!(d.shown(3000).loads.all.len(), 2);
        d.hide();
        d.take(News::New(samples(60 * MINUTE).all()[0].clone()));
        assert!(d.shown(60 * MINUTE).first.is_some());
    }

    const T: u64 = 1_800_000_000_000;

    fn file(name: &str, at: u64) -> News { News::New(File { name: name.into(), path: PathBuf::from("C:\\d").join(name), size: 1, at, icon: None, photo: None, folder: None, whose: Whose::Card }) }
    fn names(d: &Downloads) -> Vec<&str> { d.all().iter().map(|f| f.name.as_str()).collect() }

    #[test]
    fn the_newest_is_first_and_every_file_is_there_once() {
        let mut d = Downloads::default();
        for (n, at) in [("a", T), ("b", T + 1), ("a", T + 2)] { d.take(file(n, at)); }
        assert_eq!(names(&d), ["a", "b"]);
        for i in 0..100 { d.take(file(&i.to_string(), T + 3)); }
        assert_eq!(d.all().len(), MOST);
    }

    #[test]
    fn it_follows_what_happens_to_the_files() {
        let mut d = Downloads::default();
        d.take(file("a", T));
        d.take(file("b", T + 1));
        d.take(News::Moved("C:\\d\\a".into(), "C:\\d\\c".into()));
        assert_eq!((names(&d), d.all()[1].path.clone()), (vec!["b", "c"], PathBuf::from("C:\\d\\c")));
        d.take(News::Gone("C:\\d\\b".into()));
        d.take(News::Gone("C:\\other\\c".into()));
        assert_eq!(names(&d), ["c"]);
        d.remove(&PathBuf::from("C:\\d\\c"));
        assert!(d.shown(T).first.is_none());
    }

    /// What is on the card, and what is in the list.
    fn both(d: &Downloads) -> (Option<String>, Vec<&str>) { (d.shown(T).first.map(|f| f.name), names(d)) }

    #[test]
    fn what_the_user_has_taken_is_only_in_the_list() {
        let (mut d, a) = (Downloads::default(), Path::new("C:\\d\\a"));
        for (n, at) in [("b", T), ("a", T + 1)] { d.take(file(n, at)); }
        d.lift(a);
        assert_eq!(both(&d), (Some("b".into()), vec!["a", "b"]));
        d.land(a, Landed::Back, T);
        assert_eq!(both(&d), (Some("a".into()), vec!["a", "b"]), "nobody took it");
        d.lift(a);
        // Windows tells it in any order.
        d.take(News::Gone(a.into()));
        d.take(News::New(File { path: "C:\\desk\\a".into(), ..first(file("a", T + 2)) }));
        d.land(a, Landed::At("C:\\desk\\a".into()), T + 3);
        assert_eq!((both(&d), d.all()[0].path.clone()), ((Some("b".into()), vec!["a", "b"]), "C:\\desk\\a".into()));
        d.take(News::New(File { path: "C:\\desk\\a".into(), ..first(file("a", T + 4)) }));
        assert_eq!(both(&d).0, Some("b".into()), "the folder only says what the user has done");
        d.hide();
        assert_eq!(names(&d), ["a"], "it was not on the card any more");
        d.take(file("a", T + 2 * MINUTE));
        assert_eq!(both(&d).0, Some("a".into()), "downloaded once more");
    }

    #[test]
    fn what_has_been_seen_is_only_in_the_list() {
        let mut d = Downloads::default();
        for (n, at) in [("a", T), ("b", T + 1), ("c", T + 9)] { d.take(file(n, at)); }
        d.seen(T + 1);
        assert_eq!((both(&d), d.shown(T).more), ((Some("c".into()), vec!["c", "b", "a"]), 0), "the newest one came later");
        d.seen(T + 9);
        assert!(d.shown(T).is_empty() && !d.is_empty());
        d.take(file("a", T + MINUTE));
        assert_eq!(both(&d), (Some("a".into()), vec!["a", "c", "b"]), "downloaded once more");
    }

    #[test]
    fn a_file_is_found_again_on_another_drive() {
        let (new, a) = (|at| News::New(File { path: "E:\\a".into(), ..first(file("a", at)) }), Path::new("C:\\d\\a"));
        // The other drive tells us about it before or after the drop has ended, or never.
        for (before, after) in [(true, false), (false, true), (false, false)] {
            let mut d = Downloads::default();
            for (n, at) in [("b", T), ("a", T + 1), ("c", T + 2)] { d.take(file(n, at)); }
            d.lift(a);
            if before { d.take(new(T + 3)); }
            d.land(a, Landed::Away, T + 4);
            if after { d.take(new(T + 5)); }
            assert_eq!(names(&d), if before || after { vec!["c", "a", "b"] } else { vec!["c", "b"] }, "{before} {after}");
            assert!(d.all().iter().all(|f| f.name != "a" || f.path == Path::new("E:\\a") && f.whose == Whose::User(T + 4)));
        }
    }

    fn first(n: News) -> File { match n { News::New(f) => f, _ => unreachable!() } }

    #[test]
    fn they_leave_one_after_the_other() {
        let mut d = Downloads::default();
        d.take(file("a", T));
        d.take(file("b", T + 4 * MINUTE));
        assert_eq!(d.tidy(0, T + 9999 * MINUTE), None, "until the user takes them away");
        assert_eq!(d.tidy(10, T + 5 * MINUTE), Some(5 * MINUTE));
        assert_eq!((d.tidy(10, T + 10 * MINUTE), names(&d)), (Some(4 * MINUTE), vec!["b"]));
        assert_eq!(d.tidy(10, T + 14 * MINUTE), None);
    }

    #[test]
    fn news_is_only_news_for_a_moment_and_the_edge_stays_until_somebody_looks() {
        let mut d = Downloads::default();
        d.take(file("a", T));
        let s = |d: &Downloads, now| { let s = d.shown(now); (s.news, s.fresh, s.more) };
        assert_eq!(s(&d, T + 100), (Some(T), true, 0));
        assert_eq!(s(&d, T + MINUTE), (None, true, 0));
        d.look(T + MINUTE);
        assert_eq!(s(&d, T + MINUTE), (None, false, 0));
        d.take(file("b", T + 2 * MINUTE));
        assert_eq!(s(&d, T + 2 * MINUTE), (Some(T + 2 * MINUTE), true, 1));
    }

    #[test]
    fn a_download_that_begins_is_told_once() {
        let (mut d, all) = (Downloads::default(), running());
        let with = |n: usize| Loads { all: all.all[..n].to_vec(), ..Loads::default() };
        for (n, at, told) in [(1, T, Some(T)), (1, T + 1000, Some(T)), (2, T + 2000, Some(T + 2000)), (1, T + 3000, Some(T + 2000)), (1, T + 9000, None), (0, T + 9500, None)] {
            d.set_loads(with(n), at);
            assert_eq!((d.shown(at).begun, d.shown(at).is_empty()), (told, n == 0), "{n} at {}", at - T);
        }
    }

    #[test]
    fn a_paused_download_stays_but_is_no_news() {
        let (mut d, all) = (Downloads::default(), running());
        let with = |paused| Loads { all: vec![crate::loads::Load { paused, ..all.all[0].clone() }], ..Loads::default() };
        d.set_loads(with(true), T);
        assert_eq!((d.shown(T).loads.all.len(), d.shown(T).begun), (1, None), "it was paused before we came");
        d.set_loads(Loads { net: 5, ..with(false) }, T + 1000);
        assert_eq!((d.shown(T + 1000).begun, d.loads().trail.len()), (None, 1), "it goes on");
        d.set_loads(with(true), T + 2000);
        assert_eq!((d.shown(T + 2000).is_empty(), d.loads().trail.len()), (false, 0));
    }

    #[test]
    fn sizes_are_short() {
        let all = [(0, "0 bytes"), (999, "999 bytes"), (1000, "1 KB"), (184_000, "180 KB"), (1_048_576, "1.0 MB"), (3_565_158, "3.4 MB"), (52_000_000, "50 MB"), (1_480_000_000, "1.4 GB"), (5_000_000_000_000, "4.5 TB")];
        for (n, says) in all { assert_eq!(size(n), says); }
    }
}
