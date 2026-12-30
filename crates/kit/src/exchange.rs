//! What goes back and forth between this PC and phones: files the user has dropped for a phone, and files that phones have
//! sent. Files for a phone stay where they are, only their place is remembered. Plain logic, no Windows calls: the time
//! always comes from outside, in milliseconds since 1970.
use crate::downloads::{File, Landed, Whose};
use phone::{Board, Known, Moving, Offer};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// More than that nobody looks through. For more there are folders, and those can be sent as well.
pub const MOST: usize = 100;
/// Later than that it is no news any more, for example after a game.
const NEWS: u64 = 5000;
/// So long the card says that everything has been sent.
const DONE: u64 = 5000;

/// What the user can do here.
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
    /// The user has looked at the card. Everything that came up to this time leaves it.
    Seen(u64),
    Stop(u64),
    /// Turn the window to this side.
    Turn(Side),
    /// This phone has to scan a new code, or every one.
    Leave(String),
    Forget,
    /// Ask Windows to let phones reach this PC.
    Allow,
}

/// What the window above the card shows: the files, the code for a phone's camera, or the screen of a phone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side { Files, Code, Screen }

/// Where a file is on its way.
#[derive(Clone, Debug, PartialEq)]
pub enum Way {
    /// It waits for a phone.
    Waits,
    /// This phone has it, since then.
    Sent(String, u64),
    From(String),
}

#[derive(Clone, PartialEq)]
pub struct Item { pub id: u64, pub file: File, pub way: Way }

#[derive(Default)]
pub struct Exchange {
    /// The newest ones first.
    all: Vec<Item>,
    /// The user has wiped the card away. Everything is still in the window above it.
    hidden: bool,
    board: Board,
    /// When the last transfer has begun, and when something came last.
    begun: u64,
    came: u64,
    looked: u64,
    last: u64,
}

/// What the files on the card are about.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Lies { #[default] Nothing, Waits, Sent(String), From(String) }

/// Everything that is on its way right now, taken together.
#[derive(Clone, Debug, PartialEq)]
pub struct Moves { pub phone: String, pub comes: bool, pub count: usize, pub size: u64, pub share: f32 }

/// Which phone the card is for. One that has scanned the code stays known, also while its page is closed.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Whom { #[default] Nobody, Here(String), Known(String), Several }

impl Whom {
    pub fn of(all: &[Known]) -> Self {
        match (all.iter().find(|p| p.here), all) {
            (Some(p), _) => Self::Here(p.name.clone()),
            (None, []) => Self::Nobody,
            (None, [p]) => Self::Known(p.name.clone()),
            (None, _) => Self::Several,
        }
    }
}

/// What the card has to know.
#[derive(Clone, Default, PartialEq)]
pub struct Shown {
    pub files: Vec<File>,
    pub lies: Lies,
    pub whom: Whom,
    pub moves: Option<Moves>,
    /// Files have just come, at this time. `fresh`: the user has not looked at them yet.
    pub news: Option<u64>,
    pub fresh: bool,
    pub begun: Option<u64>,
    /// So many files are being held over the card right now, and whether there is room for them.
    pub over: Option<(usize, bool)>,
}

impl Shown {
    /// So many files are being held over the card.
    pub fn with(self, over: Option<usize>) -> Self { Self { over: over.map(|n| (n, n <= MOST)), ..self } }
    /// The card can only offer to take something.
    pub fn is_empty(&self) -> bool { self.files.is_empty() && self.over.is_none() && self.moves.is_none() }
}

/// What is kept for the next start.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept { pub files: Vec<PathBuf> }

impl Kept { pub fn read(text: &str) -> Self { serde_json::from_str(text).unwrap_or_default() } }

fn is_out(i: &Item) -> bool { !matches!(i.way, Way::From(_)) }

impl Exchange {
    pub fn all(&self) -> &[Item] { &self.all }
    pub fn board(&self) -> &Board { &self.board }
    pub fn is_empty(&self) -> bool { self.all.is_empty() }
    /// No phone, no files, and nothing on its way.
    pub fn is_idle(&self) -> bool { let b = self.board(); self.is_empty() && b.coming.is_empty() && !b.phones.iter().any(|p| p.here) }
    pub fn file(&self, path: &Path) -> Option<&File> { self.all.iter().map(|i| &i.file).find(|f| f.path == path) }

    fn add(&mut self, new: Vec<File>, way: Way, at: usize) {
        let new: Vec<_> = new.into_iter().map(|file| { self.last += 1; Item { id: self.last, file, way: way.clone() } }).collect();
        self.all.splice(at..at, new);
        self.all.truncate(MOST);
    }

    /// The user has dropped these on the card. Whatever lay there already comes to the top again.
    pub fn put(&mut self, new: Vec<File>) {
        self.hidden = false;
        self.all.retain(|i| new.iter().all(|n| n.path != i.file.path));
        self.add(new, Way::Waits, 0);
    }

    /// These lay there before the program was started, so they go below everything that is there by now.
    pub fn restore(&mut self, old: Vec<File>) {
        let old = old.into_iter().filter(|o| self.file(&o.path).is_none()).collect();
        self.add(old, Way::Waits, self.all.len());
    }

    /// This phone has sent them.
    pub fn came(&mut self, phone: &str, new: Vec<File>, now: u64) {
        (self.hidden, self.came) = (false, now);
        // Those that came earlier are still in the window, but the card is about the new ones.
        for i in self.all.iter_mut().filter(|i| matches!(&i.way, Way::From(p) if p != phone) && i.file.whose == Whose::Card) { i.file.whose = Whose::Seen; }
        self.all.retain(|i| new.iter().all(|n| n.path != i.file.path));
        self.add(new, Way::From(phone.into()), 0);
    }

    /// This phone has got one of them.
    pub fn sent(&mut self, id: u64, phone: &str, now: u64) { if let Some(i) = self.all.iter_mut().find(|i| i.id == id && is_out(i)) { i.way = Way::Sent(phone.into(), now); } }

    /// What is going on, as the phones tell it.
    pub fn set_board(&mut self, new: Board, now: u64) {
        let moves = |b: &Board| b.coming.len() + b.going.len();
        if moves(&new) > 0 && moves(&self.board) == 0 { (self.begun, self.hidden) = (now, false); }
        self.board = new;
    }

    /// What phones can get. A file the user holds in the hand right now stays, because it may come back.
    pub fn offers(&self) -> Vec<Offer> {
        self.all.iter().filter(|i| is_out(i)).map(|i| Offer { id: i.id, path: i.file.path.clone(), name: i.file.name.clone(), size: i.file.size, folder: i.file.folder }).collect()
    }
    /// Those that may have been deleted meanwhile.
    pub fn paths(&self) -> Vec<PathBuf> { self.all.iter().map(|i| i.file.path.clone()).collect() }

    /// The user takes these into the hand.
    pub fn lift(&mut self, files: &[PathBuf]) { for i in self.all.iter_mut().filter(|i| files.contains(&i.file.path)) { i.file.whose = Whose::Hand(None); } }

    /// The user has let go of them. What was meant for a phone and was taken by somebody else has done its waiting.
    pub fn land(&mut self, ends: &[(PathBuf, Landed)], now: u64) {
        for (path, how) in ends {
            let Some(n) = self.all.iter().position(|i| i.file.path == *path && matches!(i.file.whose, Whose::Hand(_))) else { continue };
            let i = &mut self.all[n];
            match how {
                Landed::Back => i.file.whose = Whose::Card,
                Landed::At(to) if !is_out(i) => { i.file.go_to(to.clone()); i.file.whose = Whose::User(now); }
                _ => { self.all.remove(n); }
            }
        }
    }

    /// Somebody has deleted these or put them somewhere else.
    pub fn gone(&mut self, files: &[PathBuf]) { self.all.retain(|i| matches!(i.file.whose, Whose::Hand(_)) || !files.contains(&i.file.path)); }
    pub fn remove(&mut self, path: &Path) { self.all.retain(|i| i.file.path != path); }
    pub fn clear(&mut self) { self.all.clear(); }

    /// Puts the card away until there is something new. What still waits for a phone goes on waiting.
    pub fn hide(&mut self) {
        self.hidden = true;
        for i in self.all.iter_mut().filter(|i| i.way != Way::Waits && i.file.whose == Whose::Card) { i.file.whose = Whose::Seen; }
    }
    /// The user asks for the card again.
    pub fn unhide(&mut self) { self.hidden = false; }

    /// The user has looked at what came up to this time. It goes from the card and stays in the list.
    pub fn seen(&mut self, until: u64) { for i in self.all.iter_mut().filter(|i| !is_out(i) && i.file.whose == Whose::Card && i.file.at <= until) { i.file.whose = Whose::Seen; } }
    /// They are being looked at right now, so they are no news any more.
    pub fn look(&mut self, now: u64) { self.looked = now; }

    /// What has been sent leaves the card after a moment. In how many milliseconds to ask again.
    pub fn tidy(&mut self, now: u64) -> Option<u64> {
        let mut next = None;
        for i in self.all.iter_mut().filter(|i| i.file.whose == Whose::Card) {
            if let Way::Sent(_, at) = i.way { if now >= at + DONE { i.file.whose = Whose::Seen; } else { next = Some(next.unwrap_or(u64::MAX).min(at + DONE - now)); } }
        }
        next
    }

    pub fn shown(&self, now: u64) -> Shown {
        let on = || self.all.iter().filter(|i| i.file.whose == Whose::Card && !(self.hidden && i.way == Way::Waits));
        // What came is newer than what waits, or the other way round. And as long as anything waits, not everything has been sent.
        let waits = on().any(|i| i.way == Way::Waits);
        let (lies, files) = match on().next().map(|i| &i.way) {
            None => (Lies::Nothing, vec![]),
            Some(Way::From(p)) => (Lies::From(p.clone()), on().filter(|i| !is_out(i)).map(|i| i.file.clone()).collect()),
            Some(_) if waits => (Lies::Waits, on().filter(|i| i.way == Way::Waits).map(|i| i.file.clone()).collect()),
            Some(Way::Sent(p, _)) => (Lies::Sent(p.clone()), on().filter(|i| matches!(i.way, Way::Sent(..))).map(|i| i.file.clone()).collect()),
            Some(Way::Waits) => unreachable!("this one waits"),
        };
        let (coming, going) = (&self.board.coming, &self.board.going);
        let moves = if coming.is_empty() { together(going, false) } else { together(coming, true) };
        let fresh = matches!(lies, Lies::From(_)) && self.came > self.looked;
        Shown {
            files, lies, whom: Whom::of(&self.board.phones), news: Some(self.came).filter(|at| fresh && now < at + NEWS), fresh,
            begun: Some(self.begun).filter(|at| moves.is_some() && now < at + NEWS), moves, over: None,
        }
    }

    /// For the next start. What a phone has sent lies in its folder anyway.
    pub fn text(&self) -> String {
        let files = self.all.iter().filter(|i| i.way == Way::Waits).map(|i| i.file.path.clone()).filter(|p| p.to_str().is_some()).collect();
        serde_json::to_string(&Kept { files }).unwrap_or_default()
    }
}

fn together(all: &[Moving], comes: bool) -> Option<Moves> {
    let (done, size) = all.iter().fold((0, 0), |(d, s), m| (d + m.done.min(m.what.size), s + m.what.size));
    Some(Moves { phone: all.first()?.phone.clone(), comes, count: all.iter().map(|m| m.what.count).sum(), size, share: if size == 0 { 0.0 } else { (done as f64 / size as f64) as f32 } })
}

pub fn count(n: usize) -> String { if n == 1 { "1 file".into() } else { format!("{n} files") } }

/// "3 files", or its name if there is only one.
pub fn title(files: &[File]) -> String {
    if let [one] = files { return one.name.clone() }
    let folders = files.iter().filter(|f| f.folder.is_some()).count();
    let some = |n: usize, what: &str| (n > 0).then(|| format!("{n} {what}{}", if n == 1 { "" } else { "s" }));
    [some(files.len() - folders, "file"), some(folders, "folder")].into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// How large they are together.
pub fn below(files: &[File]) -> String { crate::downloads::size(files.iter().map(|f| f.size).sum()) }

/// Made up, for pictures and the settings.
pub fn samples(now: u64) -> Exchange {
    let mut e = Exchange { looked: now, ..Exchange::default() };
    e.came("iPhone", crate::downloads::samples(now).all().to_vec(), now);
    e
}

#[cfg(test)]
mod tests {
    use super::*;
    use phone::{Known, What};

    fn file(name: &str, size: u64) -> File { File { name: name.into(), path: path(name), size, at: 1, icon: None, photo: None, folder: None, whose: Whose::Card } }
    fn path(name: &str) -> PathBuf { PathBuf::from("C:\\d").join(name) }
    fn names(e: &Exchange) -> Vec<&str> { e.all().iter().map(|i| i.file.name.as_str()).collect() }
    fn on(e: &Exchange, now: u64) -> (Lies, Vec<String>) { let s = e.shown(now); (s.lies, s.files.into_iter().map(|f| f.name).collect()) }
    fn phone(here: bool) -> Known { Known { id: "1".into(), name: "iPhone".into(), here, home: false } }

    #[test]
    fn the_newest_lie_on_top_and_nothing_lies_there_twice() {
        let mut e = Exchange::default();
        e.put(vec![file("a", 1), file("b", 1)]);
        e.put(vec![file("c", 1), file("a", 1)]);
        assert_eq!(names(&e), ["c", "a", "b"]);
        e.restore(vec![file("b", 1), file("d", 1)]);
        assert_eq!(names(&e), ["c", "a", "b", "d"], "what was there before the start goes below");
        let ids: std::collections::HashSet<_> = e.all().iter().map(|i| i.id).collect();
        assert_eq!(ids.len(), 4);
    }

    #[test]
    fn a_file_waits_is_sent_and_leaves_the_card() {
        let mut e = Exchange::default();
        e.put(vec![file("a", 1), file("b", 1)]);
        assert_eq!(on(&e, 0), (Lies::Waits, vec!["a".into(), "b".into()]));
        let first = e.offers()[0].id;
        e.sent(first, "iPhone", 1000);
        assert_eq!(on(&e, 1000), (Lies::Waits, vec!["b".into()]), "one of them still waits");
        e.sent(e.offers()[1].id, "iPhone", 2000);
        assert_eq!(on(&e, 2000).0, Lies::Sent("iPhone".into()));
        assert_eq!(e.tidy(2000), Some(4000));
        assert_eq!(e.tidy(6000), Some(1000));
        assert_eq!(e.tidy(7000), None);
        assert!(e.shown(7000).is_empty());
        assert_eq!((e.all().len(), e.offers().len()), (2, 2), "the phone may still want them again");
        assert_eq!(Kept::read(&e.text()).files, Vec::<PathBuf>::new(), "but not after a restart");
    }

    #[test]
    fn what_comes_goes_before_what_waits() {
        let mut e = Exchange::default();
        e.put(vec![file("mine", 1)]);
        e.came("iPhone", vec![file("theirs", 1)], 5000);
        let s = e.shown(5100);
        assert_eq!((s.lies.clone(), s.news, s.fresh), (Lies::From("iPhone".into()), Some(5000), true));
        assert_eq!(e.shown(5000 + NEWS).news, None);
        e.look(6000);
        assert!(!e.shown(6000).fresh);
        e.seen(1);
        assert_eq!(on(&e, 6000), (Lies::Waits, vec!["mine".into()]), "and then the other one is still there");
        assert_eq!(e.offers().len(), 1, "nobody gets back what they have sent");
    }

    #[test]
    fn what_was_taken_is_not_sent_any_more_and_the_rest_comes_back() {
        let mut e = Exchange::default();
        e.put(vec![file("a", 1), file("b", 1), file("c", 1)]);
        e.lift(&[path("a"), path("b"), path("c")]);
        assert!(e.shown(0).files.is_empty(), "all of them are in the hand");
        e.gone(&[path("a")]);
        assert_eq!(e.all().len(), 3, "whoever takes it says what becomes of it");
        e.land(&[(path("a"), Landed::At("D:\\a".into())), (path("b"), Landed::Away), (path("c"), Landed::Back)], 9);
        assert_eq!(names(&e), ["c"]);
        // A file from a phone stays in the list, wherever the user has put it.
        e.came("iPhone", vec![file("d", 1)], 10);
        e.lift(&[path("d")]);
        e.land(&[(path("d"), Landed::At("D:\\new.txt".into()))], 11);
        assert_eq!((names(&e), on(&e, 11)), (vec!["new.txt", "c"], (Lies::Waits, vec!["c".into()])));
    }

    #[test]
    fn wiping_it_away_loses_nothing() {
        let mut e = Exchange::default();
        e.put(vec![file("a", 1)]);
        e.came("iPhone", vec![file("b", 1)], 1);
        e.hide();
        assert!(e.shown(1).is_empty() && e.all().len() == 2 && e.offers().len() == 1);
        e.unhide();
        assert_eq!(on(&e, 1), (Lies::Waits, vec!["a".into()]));
        e.hide();
        e.put(vec![file("c", 1)]);
        assert_eq!(e.shown(1).files.len(), 2);
    }

    #[test]
    fn a_phone_that_asks_or_sends_brings_the_card_back() {
        let mut e = Exchange::default();
        e.put(vec![file("a", 1)]);
        e.hide();
        assert!(e.shown(0).is_empty());
        let what = |size| What { name: "a".into(), count: 2, size };
        let moving = |done, size| Moving { id: 1, phone: "Galaxy".into(), what: what(size), done };
        e.set_board(Board { coming: vec![moving(50, 100), moving(0, 100)], phones: vec![phone(false)], ..Board::default() }, 1000);
        let s = e.shown(1000);
        assert_eq!((s.moves, s.begun, s.whom), (Some(Moves { phone: "Galaxy".into(), comes: true, count: 4, size: 200, share: 0.25 }), Some(1000), Whom::Known("iPhone".into())));
        e.set_board(Board { phones: vec![phone(true)], ..Board::default() }, 2000);
        assert_eq!((e.shown(2000).begun, e.shown(2000).whom), (None, Whom::Here("iPhone".into())));
    }

    #[test]
    fn is_the_same_after_a_restart() {
        let mut e = Exchange::default();
        e.put(vec![file("a \"b\".txt", 1), file("ü.txt", 1)]);
        assert_eq!(Kept::read(&e.text()).files, [path("a \"b\".txt"), path("ü.txt")]);
        for broken in ["", "[", "{}", "[1]"] { assert!(Kept::read(broken).files.is_empty(), "{broken}"); }
    }

    #[test]
    fn says_what_lies_there() {
        let folder = |name: &str| File { folder: Some(3), ..file(name, 1024) };
        let says = |all: &[File]| (title(all), below(all));
        assert_eq!(says(&[file("a.txt", 2048)]), ("a.txt".into(), "2 KB".into()));
        assert_eq!(says(&[file("a", 1024), file("b", 1024)]), ("2 files".into(), "2 KB".into()));
        assert_eq!(says(&[file("a", 1024), folder("b")]), ("1 file, 1 folder".into(), "2 KB".into()));
        assert_eq!(says(&[folder("Trip"), folder("Work")]).0, "2 folders");
    }

    #[test]
    fn says_when_there_are_too_many() {
        let over = |n| Shown::default().with(Some(n)).over;
        assert_eq!((over(MOST), over(MOST + 1)), (Some((MOST, true)), Some((MOST + 1, false))));
    }
}
