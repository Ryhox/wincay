//! Keeps the settings on disk, and tells the running cards about changes at once.
use crate::settings::Settings;
use std::path::PathBuf;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// The cards' hidden window, which receives changes.
pub const CARDS: PCWSTR = w!("Wincay.Cards");
/// Asks them to show the code that connects a phone, or to forget all phones.
pub const CODE: u32 = WM_APP + 40;
pub const FORGET: u32 = WM_APP + 41;
/// Marks our WM_COPYDATA messages.
const LIVE: usize = 0x454E_4331;

pub struct Store {
    folder: PathBuf,
    /// Only the user's own settings are shown on the running cards, never those of another folder.
    own: bool,
}

impl Store {
    pub fn new() -> Self { Self { folder: std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default().join("Wincay"), own: true } }
    pub fn at(folder: PathBuf) -> Self { Self { folder, own: false } }
    /// A file of ours beside the settings.
    pub fn file(&self, name: &str) -> PathBuf { self.folder.join(name) }

    /// The settings, or the last good version of them, or the defaults. A damaged file is kept beside the new one.
    pub fn load(&self) -> Settings {
        let read = |name: &str| std::fs::read_to_string(self.file(name)).ok();
        let Some(text) = read("settings.json") else { return read("settings.backup.json").and_then(|t| Settings::parse(&t)).unwrap_or_default() };
        Settings::parse(&text).unwrap_or_else(|| {
            journal::problem!("The settings were damaged, so the last good ones are used. The damaged file was kept");
            let _ = std::fs::copy(self.file("settings.json"), self.file("settings.damaged.json"));
            read("settings.backup.json").and_then(|t| Settings::parse(&t)).unwrap_or_default()
        })
    }

    /// Writes a new file first and then swaps it in, so there is never half a file (MF-091).
    pub fn save(&self, s: &Settings) -> std::io::Result<()> {
        use std::io::Write;
        std::fs::create_dir_all(&self.folder)?;
        let (now, new, backup) = (self.file("settings.json"), self.file("settings.new.json"), self.file("settings.backup.json"));
        let mut f = std::fs::File::create(&new)?;
        f.write_all(s.text().as_bytes())?;
        f.sync_all()?;
        drop(f);
        // The old file becomes the backup, but only if it was a good one.
        let good = std::fs::read_to_string(&now).is_ok_and(|t| Settings::parse(&t).is_some());
        let [now, new, backup] = [now, new, backup].map(|p| HSTRING::from(p.as_path()));
        unsafe {
            if good { ReplaceFileW(&now, &new, &backup, REPLACEFILE_WRITE_THROUGH, None, None)? } else { MoveFileExW(&new, &now, MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)? }
        }
        Ok(())
    }

    /// Asks the real cards for something. They may only just be starting.
    pub fn ask(&self, what: u32) {
        if !self.own { return }
        std::thread::spawn(move || for _ in 0..50 {
            if let Ok(cards) = unsafe { FindWindowW(CARDS, None) } {
                let mut pid = 0;
                // Otherwise its window would open without the keyboard, and not close by a click somewhere else.
                unsafe { GetWindowThreadProcessId(cards, Some(&mut pid)); let _ = AllowSetForegroundWindow(pid); let _ = PostMessageW(Some(cards), what, WPARAM(0), LPARAM(0)); }
                return
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        });
    }

    /// Shows changed settings on the real cards. Returns false if they are not running.
    pub fn show_live(&self, from: HWND, s: &Settings) -> bool {
        if !self.own { return false }
        let text = s.text();
        let data = COPYDATASTRUCT { dwData: LIVE, cbData: text.len() as u32, lpData: text.as_ptr() as *mut _ };
        unsafe {
            let Ok(cards) = FindWindowW(CARDS, None) else { return false };
            // The cards must never be able to freeze the settings.
            SendMessageTimeoutW(cards, WM_COPYDATA, WPARAM(from.0 as usize), LPARAM(&raw const data as isize), SMTO_ABORTIFHUNG, 200, None);
        }
        true
    }
}

impl Default for Store { fn default() -> Self { Self::new() } }

/// Reads what `show_live` sent.
/// # Safety
/// `l` must come from a WM_COPYDATA message that is being handled.
pub unsafe fn received(l: LPARAM) -> Option<Settings> {
    unsafe {
        let data = (l.0 as *const COPYDATASTRUCT).as_ref()?;
        if data.dwData != LIVE || data.lpData.is_null() { return None }
        Settings::parse(std::str::from_utf8(std::slice::from_raw_parts(data.lpData.cast(), data.cbData as usize)).ok()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(name: &str) -> Store {
        let folder = std::env::temp_dir().join(format!("kit-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        Store::at(folder)
    }

    fn wide(w: f32) -> Settings { let mut s = Settings::default(); s.form.width = w; s }

    #[test]
    fn settings_of_another_folder_never_reach_the_cards() { assert!(!store("apart").show_live(HWND::default(), &Settings::default())); }

    #[test]
    fn saves_and_loads() {
        let s = store("saves");
        assert_eq!(s.load(), Settings::default(), "no file yet");
        for w in [250.0, 260.0] { s.save(&wide(w)).unwrap(); assert_eq!(s.load(), wide(w)); }
        std::fs::remove_dir_all(&s.folder).unwrap();
    }

    #[test]
    fn a_damaged_file_costs_one_change_and_is_kept() {
        let s = store("damaged");
        s.save(&wide(250.0)).unwrap();
        s.save(&wide(260.0)).unwrap();
        std::fs::write(s.file("settings.json"), "{\"music\":").unwrap();
        assert_eq!(s.load(), wide(250.0));
        assert_eq!(std::fs::read_to_string(s.file("settings.damaged.json")).unwrap(), "{\"music\":");
        // Saving now must not turn the damaged file into the backup.
        s.save(&wide(270.0)).unwrap();
        assert!(Settings::parse(&std::fs::read_to_string(s.file("settings.backup.json")).unwrap()).is_some());
        assert_eq!(s.load(), wide(270.0));
        std::fs::remove_dir_all(&s.folder).unwrap();
    }

    #[test]
    fn a_missing_file_falls_back_to_the_backup() {
        let s = store("missing");
        s.save(&wide(250.0)).unwrap();
        s.save(&wide(260.0)).unwrap();
        std::fs::remove_file(s.file("settings.json")).unwrap();
        assert_eq!(s.load(), wide(250.0));
        std::fs::remove_dir_all(&s.folder).unwrap();
    }
}
