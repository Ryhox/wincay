//! Looks at the files that go to a phone or have come from one. Drives may sleep or be far away, so all of it happens on
//! threads and never on the window thread (see guard.rs).
use kit::clock::now;
use kit::downloads::{File, Whose};
use kit::exchange::Kept;
use kit::icon;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

/// So many pictures are read to show them in small. The others get the icon of their kind, because reading takes time.
const PHOTOS: usize = 30;

pub enum Found {
    /// They already waited for a phone before the program was started. And whether there has ever been one.
    Kept(Vec<File>),
    /// These are no longer where they were.
    Gone(Vec<PathBuf>),
    /// This phone has sent them.
    Came(String, Vec<File>),
}

pub struct Stock { found: Arc<Mutex<Vec<Found>>>, tell: Arc<dyn Fn() + Send + Sync> }

impl Stock {
    /// `tell` is called on another thread whenever there is something in `take`.
    pub fn new(tell: impl Fn() + Send + Sync + 'static) -> Self { Self { found: Arc::default(), tell: Arc::new(tell) } }

    pub fn load(&self, k: Kept) { self.run(move || Some(Found::Kept(read(k.files)))); }
    pub fn came(&self, phone: String, files: Vec<PathBuf>) { self.run(move || Some(Found::Came(phone, read(files)))); }
    /// Looks whether they are all still there.
    pub fn check(&self, files: Vec<PathBuf>) { self.run(move || Some(files.into_iter().filter(|f| is_gone(f)).collect::<Vec<_>>()).filter(|g| !g.is_empty()).map(Found::Gone)); }
    pub fn take(&self) -> Vec<Found> { std::mem::take(&mut self.found.lock().unwrap()) }

    fn run(&self, what: impl FnOnce() -> Option<Found> + Send + 'static) {
        let (found, tell) = (self.found.clone(), self.tell.clone());
        std::thread::spawn(move || {
            unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
            if let Some(f) = what() { found.lock().unwrap().push(f); tell(); }
        });
    }
}

/// What they are and how they look. Those that are gone are left out. Call it on a thread with COM.
pub fn read(files: Vec<PathBuf>) -> Vec<File> {
    files.into_iter().filter(|f| !is_gone(f)).enumerate().map(|(i, path)| {
        let about = std::fs::metadata(&path).ok();
        // A phone gets a folder with everything in it. If that is too much, it is told so when it asks for it.
        let folder = about.as_ref().is_some_and(|m| m.is_dir()).then(|| phone::inside(&path).unwrap_or_default());
        let size = folder.map_or_else(|| about.map_or(0, |m| m.len()), |f| f.1);
        // Too large to be read means: only the icon.
        let [icon, photo] = if folder.is_some() { [icon::folder(&path), None] } else { icon::of(&path, if i < PHOTOS { size } else { u64::MAX }) };
        // The upper end of a drive has no name, only a letter.
        let name = path.file_name().map_or_else(|| path.to_string_lossy(), |n| n.to_string_lossy()).into();
        File { name, size, at: now(), icon, photo, folder: folder.map(|f| f.0), whose: Whose::Card, path }
    }).collect()
}

/// A drive that is not there may come back, so the files on it are not gone.
fn is_gone(file: &Path) -> bool { !file.exists() && file.ancestors().last().is_some_and(Path::exists) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_was_deleted_is_gone() {
        let dir = std::env::temp_dir().join(format!("wincay-stock-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("folder/deeper")).unwrap();
        std::fs::write(dir.join("folder/deeper/b.txt"), "more text").unwrap();
        std::fs::write(dir.join("a.txt"), "text").unwrap();
        let free = (b'D'..=b'Z').rev().map(|l| PathBuf::from(format!("{}:\\", l as char))).find(|d| !d.exists()).unwrap();
        let all = read(vec![dir.join("a.txt"), dir.join("gone.txt"), dir.join("folder"), free.join("on another drive.txt")]);
        assert_eq!(all.iter().map(|f| (f.name.as_str(), f.size, f.folder)).collect::<Vec<_>>(), [("a.txt", 4, None), ("folder", 9, Some(1)), ("on another drive.txt", 0, None)]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
