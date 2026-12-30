//! Finds out what is downloading right now, on a thread of its own. While nothing downloads it only reads how much has
//! arrived, every few seconds, because no event says that the network is busy. Windows wakes it when a file is new.
//! Everything else runs while something downloads. It also notices what was finished outside the folder of the inbox.
use journal::Result;
use crate::folder::{Watch, open};
use kit::programs::Handle;
use crate::inbox;
use crate::writer::{self, Online, Program, seen};
use kit::arrivals::{Arrivals, Event, Of, Ours};
use kit::clock::now;
use kit::downloads::News;
use kit::loads::{self, BUSY, Book, Load, Loads, Owner, Unit};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::Ndis::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetThreadErrorMode};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE};
use windows::core::*;

/// Between two looks: nothing arrives, something arrives but nobody saves it or a download is paused, and while
/// something downloads.
const IDLE: u32 = 3000;
const LOOKS: u32 = 1500;
const LOADS: u32 = 1000;
/// After the first new file it waits so long for more of them.
const GATHER: u32 = 250;
/// Smaller files are not worth asking about. A new one gets some time until somebody writes to it, a longer one if its
/// size was reserved, and only so many are remembered.
const SMALL: u64 = 256 << 10;
const YOUNG: u64 = 8000;
const WAITS: u64 = 5 * 60_000;
const MOST: usize = 1000;
/// Of so many new files at one look Windows is asked who has them open, and so often about the same one.
const ASKS: usize = 8;
const TRIES: u32 = 3;
/// Outside the folder for downloads a file is only shown after this time, because programs load many small ones.
const STAYS: u64 = 3000;
/// So much has to be in files that are already closed again before their program is looked for.
const CLOSED: u64 = 1 << 20;
/// Files that have been written to since then are new, in units of 100 ns.
const FRESH: u64 = 60 * 10_000_000;
/// Finished files that are remembered, and how long the same one is no news again.
const TOLD: usize = 40;
const TWICE: u64 = 10_000;
/// Drives and adapters are listed again after so many looks.
const AGAIN: u32 = 60;

type Out = Arc<Mutex<(Loads, Vec<News>)>>;

/// Looks until it is dropped. `folder`: where the inbox already tells what is finished.
pub struct Traffic { pub folder: Option<PathBuf>, stop: Arc<Handle>, wake: Arc<Handle>, begun: Arc<Mutex<Vec<PathBuf>>>, out: Out }

impl Traffic {
    /// `tell` is called on another thread whenever there is something new.
    pub fn start(folder: Option<PathBuf>, tell: impl Fn() + Send + 'static) -> Result<Self> {
        let event = |stays| unsafe { CreateEventW(None, stays, false, None) }.map(|h| Arc::new(Handle(h)));
        let (stop, wake) = (event(true)?, event(false)?);
        let (begun, out): (Arc<Mutex<Vec<PathBuf>>>, Out) = Default::default();
        let (ends, wakes, new, says, home) = (stop.clone(), wake.clone(), begun.clone(), out.clone(), folder.clone());
        std::thread::spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
                // Windows would ask for a card in an empty card reader.
                let _ = SetThreadErrorMode(SEM_FAILCRITICALERRORS, None);
            }
            let mut s = Scout::new(home.or_else(inbox::downloads));
            let mut due = Instant::now();
            loop {
                let mut any = vec![ends.0, wakes.0];
                any.extend(s.drives.iter().filter_map(|d| Some(d.watch.as_ref()?.ready.0)));
                let rest = |until: Instant| until.saturating_duration_since(Instant::now()).as_millis() as u32;
                match unsafe { WaitForMultipleObjects(&any, false, rest(due)) } {
                    WAIT_OBJECT_0 => return,
                    e if e == WAIT_TIMEOUT || e.0 == WAIT_OBJECT_0.0 + 1 => {}
                    WAIT_FAILED => return,
                    // A file on one of the drives. Most of them are none of our business.
                    _ => match unsafe { WaitForMultipleObjects(&any[..2], false, GATHER) } { WAIT_OBJECT_0 => return, WAIT_TIMEOUT if !s.hear() && rest(due) > 0 => continue, _ => {} },
                }
                let begun = std::mem::take(&mut *new.lock().unwrap());
                let (found, news) = s.look(begun);
                due = Instant::now() + Duration::from_millis(s.pause() as u64);
                let mut out = says.lock().unwrap();
                let same = out.0 == found && news.is_empty();
                out.0 = found;
                out.1.extend(news);
                drop(out);
                if !same { tell(); }
            }
        });
        Ok(Self { folder, stop, wake, begun, out })
    }

    /// A browser has begun to write this file, so there is no need to wait for the next look.
    pub fn begin(&self, file: PathBuf) { self.begun.lock().unwrap().push(file); unsafe { let _ = SetEvent(self.wake.0); } }

    /// What is downloading, and what has happened to finished files since the last time.
    pub fn take(&self) -> (Loads, Vec<News>) { let mut out = self.out.lock().unwrap(); (out.0.clone(), std::mem::take(&mut out.1)) }
}

impl Drop for Traffic { fn drop(&mut self) { unsafe { let _ = SetEvent(self.stop.0); } } }

struct Drive { root: PathBuf, watch: Option<Watch>,
    /// It can be unplugged. Whoever watches such a drive all the time keeps Windows from letting it go.
    leaves: bool }

/// A new file nobody can say yet to which download it belongs. `since`: when it was last written to.
#[derive(Default)]
struct Young { since: u64, filled: u64, reserved: bool, asked: u32 }

impl Young { fn new(since: u64) -> Self { Self { since, ..Self::default() } } }

#[derive(Default)]
struct Scout {
    home: Option<PathBuf>,
    /// The user's own folder, and which folders in it and on the drives belong to programs.
    user: Option<PathBuf>,
    own: HashMap<PathBuf, bool>,
    ours: Ours,
    looks: u32,
    net: Net,
    /// The last look, and how busy the network was then.
    last: Option<Instant>,
    speed: u64,
    /// Something is paused and may go on at any moment.
    rests: bool,
    drives: Vec<Drive>,
    disks: HashMap<PathBuf, Disk>,
    online: Online,
    book: Book,
    young: BTreeMap<PathBuf, Young>,
    /// What has happened to files that were told before.
    news: Vec<News>,
    /// Folders that had files with the name of an unfinished download in them.
    places: BTreeSet<PathBuf>,
    programs: BTreeMap<Unit, Program>,
    /// Files that may be complete, and those that have been told.
    marks: Arrivals,
    told: BTreeMap<PathBuf, u64>,
}

impl Scout {
    fn new(home: Option<PathBuf>) -> Self { Self { home, user: inbox::user(), marks: Arrivals::new(Of::Elsewhere), ..Self::default() } }

    fn busy(&self) -> bool { self.speed >= BUSY }

    /// Milliseconds until the next look.
    fn pause(&self) -> u32 {
        let wait = if self.book.is_busy(now()) { LOADS } else if self.busy() || self.rests { LOOKS } else { IDLE };
        self.marks.next(now()).map_or(wait, |ms| wait.min(ms as u32 + 1))
    }

    fn look(&mut self, begun: Vec<PathBuf>) -> (Loads, Vec<News>) {
        let ms = self.last.replace(Instant::now()).map_or(0, |t| t.elapsed().as_millis() as u64).max(1);
        if self.looks.is_multiple_of(AGAIN) { self.net.list(); self.plug(); }
        self.speed = self.net.arrived() * 1000 / ms;
        let first = self.looks == 0;
        self.looks = self.looks.wrapping_add(1);
        if first { self.places.extend(self.home.clone()); }
        self.hear();
        // What was already loading when this program was started, or was left lying there.
        if first { self.search(); }
        for f in begun { self.young.insert(f, Young::new(now())); }
        let news = RefCell::new(std::mem::take(&mut self.news));
        inbox::look(&mut self.marks, &|n| news.borrow_mut().push(n), Path::new(""));
        self.sort(!first);
        let (mut all, roots) = self.sum(ms);
        // Whatever is running goes first.
        all.sort_by_key(|l| l.paused);
        self.rests = all.iter().any(|l| l.paused);
        let mut news = news.into_inner();
        // A browser gives a file its name and then the mark, which is the same news twice.
        news.retain(|n| if let News::New(f) = n { self.told.insert(f.path.clone(), f.at).is_none_or(|at| f.at > at + TWICE) } else { true });
        if self.told.len() > TOLD && let Some(old) = self.told.iter().min_by_key(|t| t.1).map(|t| t.0.clone()) { self.told.remove(&old); }
        let drive = self.write_speed(roots, ms);
        let arrives = all.iter().any(|l| !l.paused);
        (Loads { all, net: if arrives { self.speed } else { 0 }, drive: if arrives { drive } else { 0 }, ..Loads::default() }, news)
    }

    /// Drives come and go.
    fn plug(&mut self) {
        let there = drives();
        self.drives.retain(|d| there.contains(&d.root));
        for root in there { if !self.drives.iter().any(|d| d.root == root) { let leaves = leaves(&root); self.drives.push(Drive { watch: None, leaves, root }); } }
    }

    /// Unfinished downloads in the folders where some have been before.
    fn search(&mut self) {
        let now = now();
        for f in self.places.iter().filter_map(|p| std::fs::read_dir(p).ok()).flatten().flatten().map(|f| f.path()).filter(|f| is_unfinished(f)) { self.young.entry(f).or_insert_with(|| Young::new(now)); }
    }

    /// Reads what has happened on every drive since the last time. Whether that cannot wait until the next look.
    fn hear(&mut self) -> bool {
        let (now, mut urgent, mut lost) = (now(), false, false);
        let active = self.busy() || self.book.is_busy(now);
        for d in &mut self.drives {
            if d.leaves && !active { d.watch = None; continue }
            if d.watch.is_none() { d.watch = Watch::new(&d.root, true).ok(); }
            let Some(w) = &mut d.watch else { continue };
            let Ok(all) = w.read() else { d.watch = None; continue };
            lost |= std::mem::take(&mut w.lost);
            for e in all {
                if self.ours.is(&e) { continue }
                let at = |n: &str| d.root.join(n);
                // The inbox tells what happens there.
                let elsewhere = |p: &Path| p.parent() != self.home.as_deref();
                // What programs load for themselves. Nothing that was told before lies there.
                if let Event::Added(n) | Event::Marked(n) | Event::Renamed(_, n) = &e && let p = at(n) && elsewhere(&p) && is_own(&p, self.user.as_deref(), &mut self.own) { continue }
                match e {
                    Event::Changed(_) => {}
                    Event::Added(n) => {
                        let p = at(&n);
                        urgent |= is_unfinished(&p);
                        if (self.young.len() < MOST || is_unfinished(&p)) && loads::unit(&p, Path::new("")).is_some() { self.young.insert(p, Young::new(now)); }
                    }
                    Event::Marked(n) => { let p = at(&n); if elsewhere(&p) && !is_aside(&p) { self.marks.event(Event::Marked(text(&p)), now); urgent = true; } }
                    Event::Gone(n) => { let p = at(&n); self.young.remove(&p); if self.told.remove(&p).is_some() { self.news.push(News::Gone(p)); urgent = true; } }
                    Event::Renamed(o, n) => {
                        let (o, n) = (at(&o), at(&n));
                        let young = self.young.remove(&o);
                        if let Some(at) = self.told.remove(&o) { self.told.insert(n.clone(), at); self.news.push(News::Moved(o.clone(), n.clone())); urgent = true; }
                        if is_unfinished(&o) || is_unfinished(&n) { self.places.extend(n.parent().map(Path::to_path_buf)); urgent = true; }
                        if elsewhere(&n) { self.marks.event(Event::Renamed(text(&o), text(&n)), now); }
                        if !self.book.moved(&o, &n) && (self.young.len() < MOST || is_unfinished(&n)) { self.young.insert(n, young.unwrap_or_else(|| Young::new(now))); }
                    }
                }
            }
        }
        if lost {
            self.book.missed();
            self.search();
            let gone: Vec<_> = self.told.keys().filter(|p| !p.exists()).cloned().collect();
            for p in gone { self.told.remove(&p); self.news.push(News::Gone(p)); }
        }
        urgent
    }

    /// Finds out to which download the new files belong.
    fn sort(&mut self, new: bool) {
        let (now, busy) = (now(), self.busy());
        self.young.retain(|_, y| now < y.since + if y.reserved { WAITS } else { YOUNG });
        let (touched, later): (BTreeMap<_, _>, _) = std::mem::take(&mut self.young).into_iter().partition(|(p, _)| busy || is_unfinished(p));
        self.young = later;
        if !busy && touched.is_empty() { self.online.rest(); }
        let mut open = vec![];
        for (path, mut y) in touched {
            if self.book.has(&path) { continue }
            // Without the program, only to leave out early what nobody waits for.
            let Some(unit) = loads::unit(&path, Path::new("")) else { continue };
            let Some(seen) = seen(&path) else { continue };
            if let Unit::File(_) = unit {
                if path.parent() != self.home.as_deref() && now < y.since + STAYS { self.young.insert(path, y); continue }
                let holder = writer::holder(&path);
                self.book.add(path, unit.clone(), seen, new, now);
                if let Some(w) = holder { self.programs.entry(unit).or_insert_with(|| w.program()); }
                continue
            }
            if seen.size < SMALL { self.young.insert(path, y); continue }
            // It was only moved here.
            if seen.changed + FRESH < file_time(now) { continue }
            // It lies beside others whose program is known.
            if let Some(unit) = self.book.beside(&path) { self.book.add(path, unit, seen, new, now); continue }
            let grown = seen.filled.saturating_sub(std::mem::replace(&mut y.filled, seen.filled));
            if grown > 0 { y.since = now; }
            y.reserved = seen.is_reserved();
            open.push((path, seen, y, grown));
        }
        if open.is_empty() { return }
        // Asking for all programs is the most expensive part, so it only happens for a file that is worth it.
        self.online.read();
        // Of many files that were reserved at once only one is being written, and that one knows its program.
        open.sort_by_key(|(_, _, y, grown)| (std::cmp::Reverse(*grown), y.asked));
        let mut closed = vec![];
        for (i, (path, seen, mut y, grown)) in open.into_iter().enumerate() {
            if let Some(unit) = self.book.beside(&path) { self.book.add(path, unit, seen, new, now); continue }
            let users = if i < ASKS { y.asked += 1; writer::users(&path) } else { vec![] };
            if let Some(w) = self.online.writer(&users) {
                let unit = Unit::Program(w.exe.clone());
                self.book.add(path, unit.clone(), seen, new, now);
                self.programs.entry(unit).or_insert_with(|| w.program());
            } else if users.is_empty() { closed.push((path, seen, y, grown)); } else if y.asked < TRIES { self.young.insert(path, y); }
        }
        // Some load their files so quickly that nobody has them open any more. Then it is the program that writes the most.
        let sum: u64 = closed.iter().map(|c| c.3).sum();
        let most = if sum >= CLOSED { self.online.most(sum) } else { None };
        for (path, seen, y, grown) in closed {
            let unit = self.book.beside(&path).or_else(|| most.as_ref().filter(|_| grown > 0).map(|p| Unit::Program(p.exe.clone())));
            // Somebody may still fill what is only reserved.
            let Some(unit) = unit else { if y.reserved || y.asked == 0 { self.young.insert(path, y); } continue };
            self.book.add(path, unit.clone(), seen, new, now);
            if let Some(p) = &most { self.programs.entry(unit).or_insert_with(|| p.program()); }
        }
    }

    /// Everything that is running or paused, and the drives it goes to.
    fn sum(&mut self, ms: u64) -> (Vec<Load>, BTreeSet<PathBuf>) {
        let now = now();
        let there: BTreeMap<Unit, bool> = self.programs.iter().map(|(u, p)| (u.clone(), p.is_there())).collect();
        for (f, unit) in self.book.files(now) {
            let s = seen(&f);
            let is_file = matches!(unit, Unit::File(_));
            let by = match there.get(&unit) {
                _ if is_file && self.book.is_young(&f) => self.owner(&f),
                Some(true) => Owner::There,
                _ if is_file && self.book.differs(&f, s) => self.owner(&f),
                Some(false) => Owner::Gone,
                None => if is_file { Owner::Gone } else { Owner::There },
            };
            self.book.look(&f, s, by, now);
            if !is_file && self.book.may_be_closed(&f, now) && writer::users(&f).is_empty() { self.book.closed(&f, now); }
        }
        let wrote: BTreeMap<Unit, u64> = self.programs.iter_mut().filter_map(|(u, p)| Some((u.clone(), p.wrote()?))).collect();
        let all = self.book.round(ms, self.speed, now, |u| wrote.get(u).copied());
        self.programs.retain(|u, _| self.book.knows(u));
        let (mut found, mut roots) = (vec![], BTreeSet::new());
        for n in all {
            let p = self.programs.get(&n.unit);
            let mut l = Load { program: p.map_or(String::new(), |p| p.name.clone()), icon: p.and_then(|p| p.icon.clone()), home: p.and_then(|p| p.home.clone()), done: n.done, total: n.total, speed: n.speed, paused: n.paused, ..Default::default() };
            match &n.unit {
                Unit::File(f) => (l.what, l.path) = (loads::unfinished(&f.file_name().unwrap_or_default().to_string_lossy()), f.clone()),
                Unit::Program(exe) => (l.what, l.path) = (loads::common(&n.files, exe), exe.clone()),
            }
            if l.program.is_empty() { l.program = "Download".into(); }
            if !n.paused { roots.extend(n.files.iter().filter_map(|f| root(&f.0))); }
            found.push(l);
        }
        (found, roots)
    }

    /// What a program still has to do with a file it has not finished. Remembers which program that is.
    fn owner(&mut self, f: &Path) -> Owner {
        let unit = Unit::File(f.into());
        if self.programs.get(&unit).is_some_and(|p| p.has(f)) { return Owner::Open }
        if let Some(w) = writer::holder(f) { self.programs.insert(unit, w.program()); return Owner::Open }
        if self.programs.get(&unit).is_some_and(|p| p.is_there()) { return Owner::There }
        self.programs.remove(&unit);
        Owner::Gone
    }

    /// Bytes per second that are written to these drives, by anybody.
    fn write_speed(&mut self, roots: BTreeSet<PathBuf>, ms: u64) -> u64 {
        self.disks.retain(|r, _| roots.contains(r));
        let mut sum = 0;
        for r in roots { match self.disks.get_mut(&r) { Some(d) => sum += d.wrote() * 1000 / ms, None => if let Some(d) = Disk::new(&r) { self.disks.insert(r, d); } } }
        sum
    }
}

fn text(p: &Path) -> String { p.to_string_lossy().into_owned() }
fn root(p: &Path) -> Option<PathBuf> { p.ancestors().last().map(Path::to_path_buf) }
fn is_unfinished(p: &Path) -> bool { matches!(loads::unit(p, Path::new("")), Some(Unit::File(_))) }
/// What programs keep for themselves, and what somebody only wants to open.
fn is_aside(p: &Path) -> bool { loads::unit(p, Path::new("")).is_none() || p.components().any(|c| c.as_os_str().eq_ignore_ascii_case("temp")) }
/// Lies in a folder that is hidden, or has a dot in front, right in the user's own folder or on the drive. That is where
/// programs keep what is only for themselves.
fn is_own(p: &Path, user: Option<&Path>, known: &mut HashMap<PathBuf, bool>) -> bool {
    let from = user.filter(|u| p.starts_with(u)).map_or(1, |u| u.components().count() - 1);
    // The drive and its root are two parts of a path.
    let top: PathBuf = p.components().take(from + 2).collect();
    if top == p { return false }
    *known.entry(top).or_insert_with_key(|t| t.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) || std::fs::metadata(t).is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_HIDDEN.0 != 0))
}
/// Milliseconds since 1970 the way Windows counts: in 100 ns since 1601.
fn file_time(ms: u64) -> u64 { (ms + 11_644_473_600_000) * 10_000 }

/// The roots of all drives on this PC, without those of other computers and without DVDs.
fn drives() -> Vec<PathBuf> {
    let there = unsafe { GetLogicalDrives() };
    (0..26u8).filter(|i| there >> i & 1 == 1).map(|i| format!("{}:\\", (b'A' + i) as char)).filter(|r| matches!(unsafe { GetDriveTypeW(&HSTRING::from(r)) }, DRIVE_FIXED | DRIVE_REMOVABLE)).map(Into::into).collect()
}

/// The drive itself, only to ask it something.
fn device(root: &Path) -> Result<Handle> {
    let mut name = std::ffi::OsString::from(r"\\.\");
    name.push(root.to_string_lossy().trim_end_matches('\\'));
    open(Path::new(&name), 0, FILE_FLAGS_AND_ATTRIBUTES(0))
}

/// Whether it is plugged in from outside.
fn leaves(root: &Path) -> bool {
    let ask = STORAGE_PROPERTY_QUERY { PropertyId: StorageDeviceProperty, QueryType: PropertyStandardQuery, ..Default::default() };
    let (mut d, mut n) = ([0u64; 128], 0);
    let Ok(drive) = device(root) else { return true };
    let done = unsafe { DeviceIoControl(drive.0, IOCTL_STORAGE_QUERY_PROPERTY, Some((&raw const ask).cast()), size_of_val(&ask) as u32, Some(d.as_mut_ptr().cast()), size_of_val(&d) as u32, Some(&mut n), None) };
    // Whoever does not know the question, for example a drive that only exists in software, does not leave.
    done.is_ok() && [BusTypeUsb, BusType1394, BusTypeSd, BusTypeMmc].contains(&unsafe { &*d.as_ptr().cast::<STORAGE_DEVICE_DESCRIPTOR>() }.BusType)
}

/// How much has arrived through all real network adapters. Those of a VPN would count everything twice.
#[derive(Default)]
struct Net { real: Vec<u64>, last: u64 }

impl Net {
    /// Takes half a millisecond, asking for a single one next to nothing.
    fn list(&mut self) { let new = real(); if new != self.real { (self.real, self.last) = (new, 0); } }

    /// Bytes since the last time.
    fn arrived(&mut self) -> u64 {
        let sum = self.real.iter().map(|luid| {
            let mut row = MIB_IF_ROW2 { InterfaceLuid: NET_LUID_LH { Value: *luid }, ..Default::default() };
            if unsafe { GetIfEntry2(&mut row) } == NO_ERROR { row.InOctets } else { 0 }
        }).sum();
        let last = std::mem::replace(&mut self.last, sum);
        if last == 0 { 0 } else { sum.saturating_sub(last) }
    }
}

fn real() -> Vec<u64> {
    unsafe {
        let mut table = std::ptr::null_mut();
        if GetIfTable2(&mut table) != NO_ERROR { return vec![] }
        let all = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        // The first bit: a real device. The second one: only a filter that lies on another adapter.
        let real = all.iter().filter(|r| r.InterfaceAndOperStatusFlags._bitfield & 0b11 == 0b01 && r.OperStatus == IfOperStatusUp).map(|r| r.InterfaceLuid.Value).collect();
        FreeMibTable(table.cast());
        real
    }
}

/// Counts what is written to a drive, for as long as it is there.
struct Disk { drive: Handle, last: i64 }

impl Disk {
    fn new(root: &Path) -> Option<Self> {
        let mut d = Self { drive: device(root).ok()?, last: 0 };
        d.wrote();
        Some(d)
    }

    /// Bytes since the last time.
    fn wrote(&mut self) -> u64 {
        let (mut p, mut n) = (DISK_PERFORMANCE::default(), 0);
        if unsafe { DeviceIoControl(self.drive.0, IOCTL_DISK_PERFORMANCE, None, 0, Some((&raw mut p).cast()), size_of::<DISK_PERFORMANCE>() as u32, Some(&mut n), None) }.is_err() { return 0 }
        (p.BytesWritten - std::mem::replace(&mut self.last, p.BytesWritten)).max(0) as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kit::downloads::File;

    #[test]
    fn asks_windows() {
        let mut net = Net::default();
        net.list();
        net.arrived();
        assert!(!net.real.is_empty() && net.last > 0);
        let all = drives();
        let system = PathBuf::from(format!("{}\\", std::env::var("SystemDrive").unwrap()));
        assert!(all.contains(&system) && !leaves(&system));
        assert!(Disk::new(&system).unwrap().last > 0);
    }

    #[test]
    fn leaves_the_folders_of_programs_alone() {
        let user = inbox::user().unwrap();
        let mut known = HashMap::new();
        let mut own = |p: PathBuf| is_own(&p, Some(&user), &mut known);
        assert!(own(user.join(".game/textures/index.json")));
        assert!(own(std::env::var("LOCALAPPDATA").map(PathBuf::from).unwrap().join("Game/a.part")));
        assert!(own(std::env::var("ProgramData").map(PathBuf::from).unwrap().join("Shop/a.part")));
        // The hidden folder of a copied project belongs to something the user has asked for.
        for p in [user.join("Desktop/a.zip"), user.join("Documents/project/.git/objects/a.pack"), user.join("a.zip"), "C:\\Games\\a.pak".into(), "C:\\a.zip".into()] { assert!(!own(p.clone()), "{}", p.display()); }
    }

    /// In a folder nobody has told us about: what a browser saves, and what another program has marked.
    #[test]
    fn finds_finished_downloads_everywhere() {
        // Nobody's real cards may tell about these, so they lie where only programs keep things, and only this one looks there.
        let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join(format!("wincay-traffic-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Scout { user: None, ..Scout::new(None) };
        s.look(vec![]);
        for name in ["a.pdf", "index.json"] {
            std::fs::write(dir.join(format!("{name}.crdownload")), "text").unwrap();
            std::fs::rename(dir.join(format!("{name}.crdownload")), dir.join(name)).unwrap();
        }
        for (name, mark) in [("a.pdf", "ZoneId=3"), ("b.zip", "ZoneId=3"), ("c.txt", "ZoneId=3\r\nReferrerUrl=C:\\b.zip")] {
            if name != "a.pdf" { std::fs::write(dir.join(name), "text").unwrap(); }
            std::fs::write(dir.join(format!("{name}:Zone.Identifier")), format!("[ZoneTransfer]\r\n{mark}\r\n")).unwrap();
        }
        let mut told: Vec<File> = vec![];
        for _ in 0..8 { std::thread::sleep(std::time::Duration::from_millis(300)); for n in s.look(vec![]).1 { if let News::New(f) = n && f.path.starts_with(&dir) { told.push(f); } } }
        std::fs::remove_file(dir.join("b.zip")).unwrap();
        let gone = (0..10).any(|_| { std::thread::sleep(Duration::from_millis(200)); s.look(vec![]).1.iter().any(|n| matches!(n, News::Gone(p) if *p == dir.join("b.zip"))) });
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(told.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["a.pdf", "b.zip"], "what was unpacked, or what a program loads for itself, is no download");
        assert!(gone);
    }
}
