//! Watches one folder for finished downloads or screenshots. Windows wakes the thread when something happens there, so it costs nothing
//! while nothing does. Everything that touches the disk happens here and never on the window thread (see guard.rs).
use journal::{Error, Result};
use crate::folder::Watch;
use kit::programs::Handle;
use crate::front;
use kit::arrivals::{self, Arrivals, Change, Event, Of, Ours};
use kit::clock::now;
use kit::downloads::{File, News, Whose};
use kit::icon;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::{FOLDERID_Downloads, FOLDERID_Profile, FOLDERID_Screenshots, KF_FLAG_CREATE, KF_FLAG_DEFAULT, KNOWN_FOLDER_FLAG, SHGetKnownFolderPath};
use windows::core::*;

/// Watches until it is dropped. `folder`: None for Windows' own.
pub struct Inbox { pub folder: Option<PathBuf>, stop: Arc<Handle>, news: Arc<Mutex<Vec<News>>>, lost: Arc<AtomicBool> }

/// Files written within this time are new. One that was only copied here keeps its old date.
const FRESH: Duration = Duration::from_secs(60);

impl Inbox {
    /// `tell` is called on another thread whenever there is something in `take`.
    pub fn start(of: Of, folder: Option<PathBuf>, tell: impl Fn() + Send + 'static) -> Result<Self> {
        let stop = Arc::new(Handle(unsafe { CreateEventW(None, true, false, None)? }));
        let news: Arc<Mutex<Vec<News>>> = Arc::default();
        let lost = Arc::new(AtomicBool::new(false));
        let (ends, list, at, gone) = (stop.clone(), news.clone(), folder.clone(), lost.clone());
        // Also looks for the folder there, because a sleeping disk can take seconds.
        std::thread::spawn(move || {
            unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
            let done = at.or_else(if of == Of::Screenshots { screenshots } else { downloads }).ok_or_else(Error::empty).and_then(|at| watch(&ends, |n| { list.lock().unwrap().push(n); tell(); }, &at, of));
            gone.store(done.is_err(), Ordering::Relaxed);
        });
        Ok(Self { folder, stop, news, lost })
    }

    /// The folder is not there, or not any more.
    pub fn is_lost(&self) -> bool { self.lost.load(Ordering::Relaxed) }

    pub fn take(&self) -> Vec<News> { std::mem::take(&mut self.news.lock().unwrap()) }
}

impl Drop for Inbox { fn drop(&mut self) { unsafe { let _ = SetEvent(self.stop.0); } } }

/// Windows' own folder for downloads, wherever the user has moved it.
pub fn downloads() -> Option<PathBuf> { known(&FOLDERID_Downloads, KF_FLAG_DEFAULT) }
/// Windows itself only makes it with the first screenshot, and that one should be noticed as well.
fn screenshots() -> Option<PathBuf> { known(&FOLDERID_Screenshots, KF_FLAG_CREATE) }
/// The user's own folder.
pub fn user() -> Option<PathBuf> { known(&FOLDERID_Profile, KF_FLAG_DEFAULT) }

fn known(folder: &GUID, how: KNOWN_FOLDER_FLAG) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(folder, how, None).ok()?;
        let path = p.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(p.0.cast()));
        path
    }
}

/// Opens the folder in Explorer.
pub fn show(folder: Option<PathBuf>) { std::thread::spawn(move || if let Some(f) = folder.or_else(downloads) { front::open(f) }); }

fn watch(stop: &Handle, tell: impl Fn(News), folder: &Path, of: Of) -> Result<()> {
    let (mut dir, mut all, mut ours) = (Watch::new(folder, false)?, Arrivals::new(of), Ours::default());
    loop {
        let wait = all.next(now()).map_or(INFINITE, |ms| ms as u32 + 1);
        match unsafe { WaitForMultipleObjects(&[stop.0, dir.ready.0], false, wait) } {
            WAIT_OBJECT_0 => return Ok(()),
            WAIT_TIMEOUT => {}
            _ => for e in dir.read()? {
                #[cfg(feature = "probe")]
                crate::probe::file_event(&e);
                if ours.is(&e) { continue }
                if let Event::Added(name) | Event::Renamed(_, name) = &e && arrivals::ends(name, &arrivals::UNFINISHED) { tell(News::Begun(folder.join(name))); }
                match all.event(e, now()) { Some(Change::Gone(n)) => tell(News::Gone(folder.join(n))), Some(Change::Renamed(a, b)) => tell(News::Moved(folder.join(a), folder.join(b))), None => {} }
            },
        }
        look(&mut all, &tell, folder);
    }
}

/// Tells which of them are complete now.
pub fn look(all: &mut Arrivals, tell: &impl Fn(News), folder: &Path) {
    for c in all.due(now()) {
        let path = folder.join(&c.name);
        match finished(&path, c.sure, all.needs_mark()) {
            Some(true) => tell(News::New(file(path))),
            Some(false) => all.again(c, now()),
            None => {}
        }
    }
}

/// None: this is no download. False: somebody still writes to it. `marked`: it only counts if it comes from the internet.
fn finished(path: &Path, sure: bool, marked: bool) -> Option<bool> {
    let m = std::fs::metadata(path).ok()?;
    if !m.is_file() || m.file_attributes() & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM).0 != 0 { return None }
    if sure { return Some(true) }
    if m.len() == 0 || SystemTime::now().duration_since(m.modified().ok()?).is_ok_and(|d| d > FRESH) { return None }
    // Refuses if somebody has it open for writing.
    let open = std::fs::OpenOptions::new().read(true).share_mode((FILE_SHARE_READ | FILE_SHARE_DELETE).0).open(path);
    if open.is_err() { return Some(false) }
    (!marked || from_the_internet(path)).then_some(true)
}

/// Windows and all browsers mark such files, so that nobody starts them by mistake. 3: internet, 4: known to be bad.
/// What was taken out of an archive gets the mark too, and then it says where the archive is.
fn from_the_internet(path: &Path) -> bool {
    let mut mark = path.as_os_str().to_owned();
    mark.push(":Zone.Identifier");
    std::fs::read_to_string(mark).is_ok_and(|t| is_mark(&t))
}

fn is_mark(text: &str) -> bool {
    let unpacked = |l: &str| l.strip_prefix("ReferrerUrl=").is_some_and(|from| from.as_bytes().get(1..3) == Some(b":\\"));
    text.lines().any(|l| matches!(l.trim(), "ZoneId=3" | "ZoneId=4")) && !text.lines().any(unpacked)
}

fn file(path: PathBuf) -> File {
    let size = std::fs::metadata(&path).map_or(0, |m| m.len());
    let [icon, photo] = icon::of(&path, size);
    File { name: path.file_name().unwrap_or_default().to_string_lossy().into(), path, size, at: now(), icon, photo, folder: None, whose: Whose::Card }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The whole way with real files, as a browser, another program and the user would do it.
    #[test]
    fn finds_downloads_in_a_real_folder() {
        let dir = std::env::temp_dir().join(format!("wincay-inbox-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let inbox = Inbox::start(Of::Downloads, Some(dir.clone()), move || { let _ = tx.send(()); }).unwrap();
        // Windows remembers nothing before the thread has asked for the first time.
        std::thread::sleep(Duration::from_millis(300));
        let write = |name: &str| std::fs::write(dir.join(name), "text").unwrap();
        write("report.pdf.crdownload");
        std::fs::rename(dir.join("report.pdf.crdownload"), dir.join("report.pdf")).unwrap();
        write("note.txt");
        write("chat.zip");
        std::fs::write(dir.join("chat.zip:Zone.Identifier"), "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
        std::thread::sleep(Duration::from_millis(QUIET_AND_MORE));
        std::fs::remove_file(dir.join("report.pdf")).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        let mut told: Vec<String> = inbox.take().into_iter().map(|n| match n { News::New(f) => format!("+{} {}", f.name, f.size), News::Gone(p) => format!("-{}", p.file_name().unwrap().display()), News::Moved(a, b) => format!("{} > {}", a.display(), b.display()), News::Begun(p) => format!("...{}", p.file_name().unwrap().display()) }).collect();
        told.retain(|t| !t.contains("crdownload"));
        assert_eq!(told, ["+report.pdf 4", "+chat.zip 4", "-report.pdf"], "a file somebody made here is no download");
        assert!(rx.try_recv().is_ok());
        drop(inbox);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    const QUIET_AND_MORE: u64 = 2200;

    #[test]
    fn finds_screenshots_in_a_real_folder() {
        let dir = std::env::temp_dir().join(format!("wincay-shots-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("old.png"), "text").unwrap();
        let inbox = Inbox::start(Of::Screenshots, Some(dir.clone()), || {}).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        std::fs::write(dir.join("new.png"), "text").unwrap();
        std::thread::sleep(Duration::from_millis(600));
        let told: Vec<_> = inbox.take().into_iter().filter_map(|n| if let News::New(f) = n { Some(f.name) } else { None }).collect();
        assert_eq!(told, ["new.png"]);
        drop(inbox);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn what_was_unpacked_is_no_download() {
        assert!(is_mark("[ZoneTransfer]\r\nZoneId=3\r\nReferrerUrl=https://a.example/\r\nHostUrl=https://a.example/b.zip\r\n"));
        assert!(!is_mark("[ZoneTransfer]\r\nZoneId=3\r\nReferrerUrl=C:\\Users\\me\\b.zip\r\n"));
        assert!(!is_mark("[ZoneTransfer]\r\nZoneId=1\r\n"));
    }
}
