//! What is downloading right now, worked out from the files that programs are writing. It is the same for every program:
//! all that counts is what Windows says about files and programs. Plain logic: everything that has to be asked from
//! Windows comes from outside, and so does the time, in milliseconds.
use crate::arrivals::{self, UNFINISHED};
use crate::song::Picture;
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

/// The program a download can be paused or stopped in: its process, and the file it was started from.
#[derive(Clone, Debug, PartialEq)]
pub struct Home { pub pid: u32, pub exe: PathBuf }

/// One download that is running or paused.
#[derive(Clone, Default)]
pub struct Load {
    /// What it is. None: nobody can tell, only which program it is.
    pub what: Option<String>,
    pub program: String,
    pub icon: Option<Arc<Picture>>,
    /// Bytes that are there.
    pub done: u64,
    /// Bytes in all, if they are known.
    pub total: Option<u64>,
    /// Bytes per second.
    pub speed: u64,
    /// Where it goes.
    pub path: PathBuf,
    pub home: Option<Home>,
    /// Nothing arrives, but its program may go on with it.
    pub paused: bool,
}

/// The picture follows from the program.
impl PartialEq for Load { fn eq(&self, o: &Self) -> bool { (&self.what, &self.program, self.done, self.total, self.speed, &self.path, &self.home, self.paused, self.icon.is_some()) == (&o.what, &o.program, o.done, o.total, o.speed, &o.path, &o.home, o.paused, o.icon.is_some()) } }

impl Load {
    pub fn title(&self) -> String { self.what.clone().unwrap_or_else(|| self.program.clone()) }
    /// From 0 to 1, if the size is known.
    pub fn share(&self) -> Option<f32> { self.total.filter(|t| *t > 0).map(|t| (self.done as f32 / t as f32).min(1.0)) }
}

/// Everything that is running or paused, and the speed of the whole connection and of the drives it goes to.
#[derive(Clone, Default, PartialEq)]
pub struct Loads { pub all: Vec<Load>, pub net: u64, pub drive: u64,
    /// Both speeds of the last minute, the newest ones at the end.
    pub trail: Vec<(u64, u64)> }

impl Loads {
    /// At least one of them is not paused.
    pub fn runs(&self) -> bool { self.all.iter().any(|l| !l.paused) }
}

/// What belongs together in one line.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Unit {
    /// A file whose name says that it is not complete yet.
    File(PathBuf),
    /// Everything else a program writes.
    Program(PathBuf),
}

/// Where programs keep what nobody waits for. Watching a film must not look like a download.
const ASIDE: [&str; 7] = ["indexeddb", "local storage", "session storage", "service worker", "logs", "crashpad", "prefetch"];
const NOISE: [&str; 12] = ["log", "etl", "ldb", "sqlite", "sqlite-wal", "sqlite-journal", "db-wal", "db-journal", "evtx", "lock", "pma", "mdmp"];
/// Names of folders that say nothing about what is inside.
const PLAIN: [&str; 28] = ["pack", "objects", "bin", "cache", "content", "data", "chunks", "downloading", "download", "downloads", "files", "game", "install", "installer", "local", "locallow", "packages", "package", "pending", "roaming", "staging", "temp", "tmp", "update", "updates", "win64", "x64", "common"];
/// Above these there is only the PC itself.
const TOPS: [&str; 7] = ["users", "appdata", "programdata", "program files", "program files (x86)", "windows", "windowsapps"];

fn parts(path: &Path) -> Vec<String> { path.components().filter_map(|c| if let Component::Normal(n) = c { Some(n.to_string_lossy().into_owned()) } else { None }).collect() }
fn among(name: &str, all: &[&str]) -> bool { all.iter().any(|a| name.eq_ignore_ascii_case(a)) }

/// To which download a file belongs. None: to none.
pub fn unit(path: &Path, program: &Path) -> Option<Unit> {
    let all = parts(path);
    let name = all.last()?;
    if arrivals::ends(name, &UNFINISHED) { return Some(Unit::File(path.into())) }
    if arrivals::ends(name, &NOISE) || all[..all.len() - 1].iter().any(|p| among(p, &ASIDE) || p.to_lowercase().contains("cache")) { return None }
    Some(Unit::Program(program.into()))
}

/// The name a file will have once it is complete. Some browsers only give it a number at first, in the language of the
/// user, and some give it random letters.
pub fn unfinished(name: &str) -> Option<String> {
    let name = name.rsplit_once('.')?.0;
    let kind = name.rsplit_once('.');
    kind.filter(|(stem, kind)| !stem.is_empty() && (1..=8).contains(&kind.len()) && kind.chars().all(char::is_alphanumeric) && !random(stem)).map(|_| name.into())
}

/// A name that no human has given: only digits, or letters and digits without any order.
fn random(stem: &str) -> bool {
    let has = |f: fn(&char) -> bool| stem.chars().any(|c| f(&c));
    stem.chars().all(|c| c.is_ascii_digit()) || (stem.len() == 8 && !stem.contains(' ') && has(char::is_ascii_uppercase) && has(char::is_ascii_lowercase) && has(char::is_ascii_digit)) || (stem.len() >= 16 && stem.chars().all(|c| c.is_ascii_hexdigit() || c == '-'))
}

/// How many folders at the beginning of a path are only the PC itself, or the user.
fn top(path: &[String]) -> usize {
    let top = path.iter().rposition(|p| among(p, &TOPS)).map_or(0, |i| i + 1);
    // Below "Users" comes the name of the user, which is no download either.
    if top > 0 && path[top - 1].eq_ignore_ascii_case("users") { top + 1 } else { top }
}

/// What several files have in common, in words: the one large file, or the folder they are in. `program`: the file of the
/// program that writes them, because a folder with its name says nothing new.
pub fn common(files: &[(PathBuf, u64)], program: &Path) -> Option<String> {
    let all: u64 = files.iter().map(|f| f.1).sum();
    let (big, size) = files.iter().max_by_key(|f| f.1)?;
    if *size >= all / 10 * 8 || files.len() == 1 {
        let name = big.file_name()?.to_string_lossy().into_owned();
        let (stem, kind) = name.rsplit_once('.').unwrap_or((&name, ""));
        if !kind.is_empty() && !among(kind, &["tmp", "temp", "bin", "dat", "chunk", "pack"]) && !random(stem) { return Some(name) }
    }
    let mut shared = parts(files.first()?.0.parent()?);
    for (f, _) in files { let other = parts(f.parent()?); let same = shared.iter().zip(&other).take_while(|(a, b)| a == b).count(); shared.truncate(same); }
    let mine = program.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
    let name = shared.get(top(&shared)..)?.iter().rev().find(|p| !p.starts_with('.') && !among(p, &PLAIN) && !random(p))?;
    (mine.len() < 3 || !name.to_lowercase().contains(&mine)).then(|| name.clone())
}

/// A file as it was at the last look.
struct Track { unit: Unit, seen: Seen, grown: u64, at: u64,
    /// More has been written to it since it was first seen, so it was not just left lying there.
    moved: bool,
    /// Its program is still running, and at so many looks in a row it had the file open.
    there: bool, open: u32,
    /// Open twice in a row, so it is not only being copied by somebody.
    held: bool, looks: u32 }

impl Track {
    fn is_fresh(&self, now: u64) -> bool { now < self.at + PAUSE && (self.moved || matches!(self.unit, Unit::Program(_))) }
    /// Its program can go on with it.
    fn waits(&self) -> bool { self.there && match self.unit { Unit::File(_) => self.moved || self.held, Unit::Program(_) => self.seen.is_reserved() } }
}

/// What the program behind a file has to do with it right now.
#[derive(Clone, Copy, PartialEq)]
pub enum Owner { Gone, There,
    /// It has the file open.
    Open }

/// What one look at a file has shown. `changed`: when it was last written to, in any unit. `filled`: what has really been
/// written. The rest is only reserved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen { pub size: u64, pub changed: u64, pub filled: u64 }

impl Seen { pub fn is_reserved(&self) -> bool { self.filled + SLACK < self.size } }

/// What is known about one download as a whole.
#[derive(Default)]
struct Group {
    since: u64,
    /// When something last happened.
    at: u64,
    /// Bytes the program has written for it, and those in files that are complete.
    wrote: u64,
    full: u64,
    /// It has been shown, so it does not simply disappear when it is paused.
    told: bool,
    /// How much it is in all was known, so it still is when only the last bit is missing.
    sized: bool,
    /// Nobody knows how much it is: files were missed, were there before us, or are not filled from beginning to end.
    vague: bool,
}

impl Group { fn leave(&mut self, s: Seen) { if !s.is_reserved() { self.full += s.size; } } }

#[derive(Default)]
pub struct Book { files: BTreeMap<PathBuf, Track>, groups: BTreeMap<Unit, Group>,
    /// Where the next look at files that are waiting begins.
    turn: usize }

/// Bytes per second from which on somebody may be downloading.
pub const BUSY: u64 = 150_000;
/// So long nothing may happen until a download counts as over or paused.
const PAUSE: u64 = 6000;
/// A file that has just been closed stays so long, because the next one may follow.
const NEXT: u64 = 1500;
/// A program has to write so long and so much until it looks like a download. Other files say so themselves.
const LONG: u64 = 3000;
const MUCH: u64 = 3 << 20;
/// Windows counts in blocks, so so much may be missing from a file that is complete.
const SLACK: u64 = 1 << 20;
/// After so many looks it is known whose file it is.
const SURE: u32 = 4;
/// More files at once than that say nothing new.
const FILES: usize = 1000;
/// So many files that are waiting for their turn are looked at in one go.
const TURN: usize = 12;

/// Everything one download is made of at this moment.
pub struct Now { pub unit: Unit, pub files: Vec<(PathBuf, u64)>, pub speed: u64,
    /// 0: nobody knows.
    pub done: u64,
    pub total: Option<u64>,
    pub paused: bool }

#[cfg(test)]
impl Now { fn share(&self) -> Option<u64> { self.total.map(|t| self.done * 100 / t) } }

impl Book {
    /// Files that have to be looked at: all that are being written, and some of the others.
    pub fn files(&mut self, now: u64) -> Vec<(PathBuf, Unit)> {
        let (hot, cold): (Vec<_>, Vec<_>) = self.files.iter().partition(|(_, t)| t.is_fresh(now) || matches!(t.unit, Unit::File(_)));
        let from = if self.turn < cold.len() { self.turn } else { 0 };
        self.turn = from + TURN;
        hot.into_iter().chain(cold.into_iter().skip(from).take(TURN)).map(|(p, t)| (p.clone(), t.unit.clone())).collect()
    }
    /// Something is on its way. What is paused is not, but it may go on.
    pub fn is_busy(&self, now: u64) -> bool { self.files.values().any(|t| t.is_fresh(now)) || self.groups.iter().any(|(u, g)| matches!(u, Unit::Program(_)) && now < g.at + PAUSE) }
    pub fn has(&self, path: &Path) -> bool { self.files.contains_key(path) }
    /// Whether it still knows anything of this download.
    pub fn knows(&self, unit: &Unit) -> bool { self.files.values().any(|t| t.unit == *unit) }

    /// `new`: somebody has just begun to write it, and it was not left lying there by a browser.
    pub fn add(&mut self, path: PathBuf, unit: Unit, seen: Seen, new: bool, now: u64) {
        if self.files.contains_key(&path) { return }
        if self.files.len() >= FILES { return self.missed() }
        let g = self.groups.entry(unit.clone()).or_insert_with(|| Group { since: now, at: now, ..Group::default() });
        g.vague |= !new;
        // Written before anybody counted.
        if g.since == now { g.wrote += seen.filled; }
        self.files.insert(path, Track { unit, seen, grown: 0, at: now, moved: new, there: true, open: 0, held: false, looks: 0 });
    }

    /// The download a new file belongs to although nobody has it open: it lies beside the files of one that is running.
    pub fn beside(&self, path: &Path) -> Option<Unit> {
        let mine = parts(path.parent()?);
        self.files.iter().filter(|(_, t)| matches!(t.unit, Unit::Program(_))).find(|(p, _)| {
            let other = p.parent().map(parts).unwrap_or_default();
            let same = mine.iter().zip(&other).take_while(|(a, b)| a == b).count();
            same > top(&mine) && same + 3 >= other.len()
        }).map(|(_, t)| t.unit.clone())
    }

    /// Windows could not tell us of every file.
    pub fn missed(&mut self) { for g in self.groups.values_mut() { g.vague = true; } }

    /// It has another name now, which many programs do with a file that is complete. Whether it was one of these.
    pub fn moved(&mut self, from: &Path, to: &Path) -> bool {
        let is_ours = self.files.get(from).is_some_and(|t| matches!(t.unit, Unit::Program(_)));
        if is_ours && let Some(t) = self.files.remove(from) { self.files.insert(to.into(), t); }
        is_ours
    }

    /// None: the file is not there any more.
    pub fn look(&mut self, path: &Path, s: Option<Seen>, by: Owner, now: u64) {
        let Some(s) = s else {
            // Many programs put a file in its place as soon as it is complete.
            if let Some(t) = self.files.remove(path) && let Some(g) = self.groups.get_mut(&t.unit) { g.leave(t.seen); }
            return
        };
        let Some(t) = self.files.get_mut(path) else { return };
        if s.filled > t.seen.filled { t.grown += s.filled - t.seen.filled; t.moved = true; }
        if s != t.seen { t.at = now; }
        t.seen = s;
        (t.there, t.open, t.looks) = (by != Owner::Gone, if by == Owner::Open { t.open + 1 } else { 0 }, t.looks + 1);
        t.held |= t.open >= 2;
    }

    /// It is not certain yet whose file this is. Asking Windows for that is slow, so nobody should do it all the time.
    pub fn is_young(&self, path: &Path) -> bool { self.files.get(path).is_some_and(|t| t.looks < SURE) }
    pub fn differs(&self, path: &Path, s: Option<Seen>) -> bool { self.files.get(path).is_some_and(|t| Some(t.seen) != s) }
    /// Only whoever has it open can say whether it is complete.
    pub fn may_be_closed(&self, path: &Path, now: u64) -> bool { self.files.get(path).is_some_and(|t| t.is_fresh(now) && t.at < now && !t.seen.is_reserved()) }

    /// Nobody writes to the file any more.
    pub fn closed(&mut self, path: &Path, now: u64) { if let Some(t) = self.files.get_mut(path) { t.at = t.at.min((now + NEXT).saturating_sub(PAUSE)); } }

    /// What belongs together, after the files have been looked at. `ms`: since the last time. `net`: what arrives on this
    /// PC, in bytes per second. `wrote`: how much the program behind a download has written since then, if that is known.
    pub fn round(&mut self, ms: u64, net: u64, now: u64, wrote: impl Fn(&Unit) -> Option<u64>) -> Vec<Now> {
        let groups = &mut self.groups;
        self.files.retain(|_, t| {
            let stays = t.is_fresh(now) || t.waits() || matches!(t.unit, Unit::File(_));
            if !stays && let Some(g) = groups.get_mut(&t.unit) { g.leave(t.seen); }
            stays
        });
        let mut all: BTreeMap<Unit, (Now, bool, bool)> = BTreeMap::new();
        for (path, t) in &mut self.files {
            let fresh = t.is_fresh(now);
            if !fresh && !t.waits() { continue }
            let (n, runs, reserved) = all.entry(t.unit.clone()).or_insert_with(|| (Now { unit: t.unit.clone(), files: vec![], speed: 0, done: 0, total: None, paused: false }, false, false));
            n.files.push((path.clone(), t.seen.size));
            n.speed += std::mem::take(&mut t.grown) * 1000 / ms.max(1);
            n.done += t.seen.filled;
            *runs |= fresh;
            *reserved |= t.seen.is_reserved();
        }
        self.groups.retain(|u, _| self.files.values().any(|t| t.unit == *u));
        all.into_values().filter_map(|(mut n, runs, reserved)| {
            let g = self.groups.get_mut(&n.unit)?;
            let wrote = wrote(&n.unit);
            let rate = wrote.unwrap_or(0) * 1000 / ms.max(1);
            g.wrote += wrote.unwrap_or(0);
            // Filled out of order, a file looks fuller than it is. It never takes more than its program writes.
            if wrote.is_some() { n.speed = n.speed.min(rate); }
            let sure = matches!(n.unit, Unit::File(_));
            // Of many files that are waiting, the one that is being written may not have had its turn yet.
            if n.speed > 0 || sure && runs || reserved && rate >= BUSY && net >= BUSY { g.at = now; }
            n.paused = if sure { !runs } else { now >= g.at + PAUSE };
            let (size, done) = (g.full + n.files.iter().map(|f| f.1).sum::<u64>(), g.full + n.done);
            // More in the files than the program has ever written: the end was written first, and what lies before it is empty.
            g.vague |= done > g.wrote + size / 20 + SLACK;
            g.sized = (reserved || g.sized) && !g.vague;
            if g.sized { (n.done, n.total) = (done, Some(size)); } else if reserved || n.files.len() > 1 || g.full > 0 { n.done = 0; }
            if n.paused { n.speed = 0; return (sure || g.told && reserved).then_some(n) }
            if n.speed == 0 { n.speed = rate; }
            // A program that writes a lot while next to nothing arrives is copying or unpacking.
            if !sure && net * 4 < n.speed.min(BUSY * 4) { return None }
            g.told |= sure || now - g.since >= LONG && done.min(if wrote.is_some() { g.wrote } else { done }) >= MUCH;
            g.told.then_some(n)
        }).collect()
    }
}

/// "18 MB/s".
pub fn pace(speed: u64) -> String { format!("{}/s", crate::downloads::size(speed)) }

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"D:\Apps\Tool\tool.exe";
    fn of(path: &str) -> Option<Unit> { unit(Path::new(path), Path::new(EXE)) }
    /// A file that is written from its beginning to its end.
    fn grows(size: u64) -> Option<Seen> { Some(Seen { size, changed: size, filled: size }) }
    /// One whose size was reserved first.
    fn fills(filled: u64, size: u64) -> Option<Seen> { Some(Seen { size, changed: filled, filled }) }
    const MB: u64 = 1 << 20;

    #[test]
    fn knows_what_a_file_belongs_to() {
        assert_eq!(of(r"C:\Users\me\Downloads\film.mkv.crdownload"), Some(Unit::File(r"C:\Users\me\Downloads\film.mkv.crdownload".into())));
        assert_eq!(of(r"E:\Games\Golf\save.dat"), Some(Unit::Program(EXE.into())));
        for quiet in [r"C:\Users\me\AppData\Local\Browser\Cache\Cache_Data\f_0001", r"C:\a\b\state.ldb", r"C:\a\Logs\x.txt", r"C:\a\b\main.log"] { assert_eq!(of(quiet), None, "{quiet}"); }
    }

    #[test]
    fn finds_a_name_only_where_there_is_one() {
        let u = |n: &str| unfinished(n);
        assert_eq!(u("film.mkv.crdownload"), Some("film.mkv".into()));
        assert_eq!([u("Unconfirmed 519439.crdownload"), u("Nicht bestätigt 519439.crdownload"), u("aB3dE9xZ.part"), u("aB3dE9xZ.zip.part")], [None, None, None, None]);
        let c = |all: &[(&str, u64)]| common(&all.iter().map(|(p, n)| (PathBuf::from(p), *n)).collect::<Vec<_>>(), Path::new(r"D:\Apps\Shop\shop.exe"));
        assert_eq!(c(&[(r"C:\Users\me\Desktop\ubuntu.iso", 900)]), Some("ubuntu.iso".into()));
        assert_eq!(c(&[(r"D:\Games\Golf\data\a.idx", 500), (r"D:\Games\Golf\data\b.idx", 400), (r"D:\Games\Golf\x\c.idx", 400)]), Some("Golf".into()));
        assert_eq!(c(&[(r"C:\Users\me\AppData\Local\Temp\a.tmp", 500), (r"C:\Users\me\AppData\Local\Temp\b.tmp", 400)]), None);
        assert_eq!(c(&[(r"C:\code\terminal\.git\objects\pack\tmp_pack_x9Fq2a", 500)]), Some("terminal".into()));
        assert_eq!(c(&[(r"C:\Users\me\a.tmp", 500), (r"C:\Users\me\b.tmp", 400)]), None, "never the name of the user");
        assert_eq!(c(&[(r"E:\Games\shopapps\downloading\1091500\a.idx", 500), (r"E:\Games\shopapps\downloading\1091500\x\b.idx", 400)]), None, "a number, and then only the program itself");
    }

    #[test]
    fn a_program_has_to_write_for_a_while() {
        let mut b = Book::default();
        let (file, film) = (PathBuf::from("a.iso"), PathBuf::from("b.crdownload"));
        b.add(file.clone(), Unit::Program("p".into()), grows(0).unwrap(), true, 0);
        b.add(film.clone(), Unit::File(film.clone()), grows(0).unwrap(), true, 0);
        assert!(b.is_busy(0), "a file with such a name means it from the first moment on");
        let mut seen = vec![];
        for s in 1..=4u64 {
            for f in [&file, &film] { b.look(f, grows(s * MB), Owner::Open, s * 1000); }
            let r = b.round(1000, MB, s * 1000, |_| None);
            seen.push(r.len());
            assert!(r.iter().all(|n| n.speed == MB));
        }
        assert_eq!(seen, [1, 1, 2, 2]);
        b.look(&film, None, Owner::Gone, 5000);
        assert_eq!(b.round(1000, MB, 5000, |_| None).len(), 1, "a file that is gone is complete or was stopped");
        assert_eq!(b.round(1000, 0, 4000 + PAUSE, |_| None).len(), 0, "nothing was reserved, so nothing says that something is missing");
    }

    #[test]
    fn copying_is_no_download() {
        let (mut b, f) = (Book::default(), PathBuf::from("a.iso"));
        b.add(f.clone(), Unit::Program("p".into()), grows(0).unwrap(), true, 0);
        for s in 1..=6u64 { b.look(&f, grows(s * 90 * MB), Owner::Open, s * 1000); assert!(b.round(1000, 1000, s * 1000, |_| None).is_empty()); }
    }

    #[test]
    fn a_paused_file_can_go_on() {
        let (mut b, f) = (Book::default(), PathBuf::from("b.crdownload"));
        b.add(f.clone(), Unit::File(f.clone()), grows(5).unwrap(), false, 0);
        // How many there are, whether they are paused, and whether something is on its way.
        let mut at = |s: u64, size, by| { b.look(&f, grows(size), by, s * 1000); let r = b.round(1000, 0, s * 1000, |_| None); (r.len(), r.iter().any(|n| n.paused), b.is_busy(s * 1000)) };
        assert_eq!(at(1, 5, Owner::Gone), (0, false, false), "left lying there long ago");
        assert_eq!(at(2, 5, Owner::Open), (0, false, false), "somebody makes a copy of it");
        assert_eq!(at(3, 5, Owner::Open), (1, true, false), "it was paused before we came");
        assert_eq!(at(4, 6, Owner::Open), (1, false, true));
        assert_eq!(at(30, 6, Owner::There), (1, true, false), "the browser has let go of the file");
        assert_eq!(at(31, 7, Owner::Open), (1, false, true));
        assert_eq!(at(60, 7, Owner::Gone), (0, false, false), "the browser was closed");
    }

    #[test]
    fn a_file_that_was_closed_leaves_soon() {
        let (mut b, f) = (Book::default(), PathBuf::from("a.iso"));
        b.add(f.clone(), Unit::Program("p".into()), grows(0).unwrap(), true, 0);
        for s in 1..=5u64 { b.look(&f, grows(s * MB), Owner::Open, s * 1000); b.round(1000, MB, s * 1000, |_| None); }
        b.closed(&f, 5000);
        assert_eq!((b.round(1000, MB, 6000, |_| None).len(), b.round(1000, MB, 5000 + NEXT, |_| None).len()), (1, 0));
    }

    /// Programs that load many files often reserve all of them first, and fill one after the other.
    #[test]
    fn what_is_only_reserved_tells_how_far_it_is_and_that_it_is_paused() {
        let mut b = Book::default();
        let files: Vec<PathBuf> = (0..4).map(|i| format!(r"E:\Games\Golf\data\{i}.pak").into()).collect();
        let me = Unit::Program(EXE.into());
        for f in &files { b.add(f.clone(), me.clone(), fills(0, 100 * MB).unwrap(), true, 0); }
        // So much of it is there at this second. What the program writes is known as well.
        let mut at = |s: u64, all: u64, wrote: u64, there: bool| {
            for (i, f) in files.iter().enumerate() { b.look(f, fills(all.saturating_sub(i as u64 * 100).min(100) * MB, 100 * MB), if there { Owner::There } else { Owner::Gone }, s * 1000); b.closed(f, s * 1000); }
            let r = b.round(1000, wrote * MB, s * 1000, |_| Some(wrote * MB));
            r.first().map(|n| (n.share(), n.speed / MB, n.paused))
        };
        assert_eq!([at(1, 10, 10, true), at(2, 20, 10, true)], [None, None], "not long enough");
        assert_eq!(at(3, 30, 10, true), Some((Some(7), 10, false)));
        for s in 4..=20 { at(s, s * 10, 10, true); }
        assert_eq!(at(21, 210, 10, true), Some((Some(52), 10, false)));
        assert_eq!(at(22, 210, 0, true), Some((Some(52), 0, false)), "a short break");
        assert_eq!(at(40, 210, 0, true), Some((Some(52), 0, true)));
        assert_eq!(at(4000, 210, 0, true), Some((Some(52), 0, true)), "however long it takes");
        assert_eq!(at(4001, 220, 10, true), Some((Some(55), 10, false)), "it goes on");
        assert_eq!(at(4002, 400, 180, true), Some((Some(100), 180, false)), "the last bit");
        assert_eq!(at(4010, 400, 0, true), None, "nothing is missing any more");
    }

    #[test]
    fn a_wrong_percentage_is_worse_than_none() {
        let (mut b, f) = (Book::default(), PathBuf::from(r"E:\x\a.bin"));
        b.add(f.clone(), Unit::Program("p".into()), fills(0, 100 * MB).unwrap(), true, 0);
        let mut r = vec![];
        // The end was written first, so Windows says that the file is nearly full.
        for s in 1..=5u64 { b.look(&f, fills(90 * MB + s, 100 * MB), Owner::Open, s * 1000); r = b.round(1000, 2 * MB, s * 1000, |_| Some(2 * MB)); }
        assert_eq!((r.len(), r[0].total, r[0].done, r[0].speed), (1, None, 0, 1), "not 90%");
        for s in 6..=60u64 { b.look(&f, fills(90 * MB + s, 100 * MB), Owner::Open, s * 1000); r = b.round(1000, 2 * MB, s * 1000, |_| Some(2 * MB)); }
        assert_eq!(r[0].total, None, "and it never comes back, because now it would only look right");
    }

    #[test]
    fn a_program_may_write_more_than_the_download() {
        let (mut b, f) = (Book::default(), PathBuf::from(r"E:\x\a.bin"));
        // It was found late, and it unpacks what it loads, so it writes everything twice.
        b.add(f.clone(), Unit::Program("p".into()), fills(20 * MB, 100 * MB).unwrap(), true, 0);
        let mut r = vec![];
        for s in 1..=5u64 { b.look(&f, fills((20 + s * 5) * MB, 100 * MB), Owner::Open, s * 1000); r = b.round(1000, 5 * MB, s * 1000, |_| Some(10 * MB)); }
        assert_eq!(r[0].share(), Some(45));
    }

    #[test]
    fn a_file_with_a_new_name_is_still_the_same() {
        let (mut b, me) = (Book::default(), Unit::Program("p".into()));
        for f in ["a.new", "b.new"] { b.add(f.into(), me.clone(), fills(0, 10 * MB).unwrap(), true, 0); }
        for s in 1..=4u64 { b.look(Path::new("a.new"), fills(s * 2 * MB, 10 * MB), Owner::Open, s * 1000); b.round(1000, 2 * MB, s * 1000, |_| Some(2 * MB)); }
        assert!(b.moved(Path::new("a.new"), Path::new("a.pak")) && !b.moved(Path::new("c"), Path::new("d")));
        b.look(Path::new("a.pak"), fills(10 * MB, 10 * MB), Owner::There, 5000);
        assert_eq!(b.round(1000, 2 * MB, 5000, |_| Some(2 * MB))[0].share(), Some(50));
    }

    #[test]
    fn files_that_lie_beside_each_other_belong_together() {
        let mut b = Book::default();
        b.add(r"E:\Games\Golf\data\a.pak".into(), Unit::Program(EXE.into()), fills(0, MB).unwrap(), true, 0);
        let near = |p: &str| b.beside(Path::new(p)).is_some();
        assert_eq!([near(r"E:\Games\Golf\bin\golf.exe"), near(r"E:\Games\Golf\data\maps\b.pak"), near(r"E:\Photos\a.jpg"), near(r"C:\Users\me\a.txt")], [true, true, false, false]);
    }
}
