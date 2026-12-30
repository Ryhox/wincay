//! Lets the user pick a folder in Windows' own dialog. On a thread of its own, so our window goes on meanwhile.
use journal::{Error, Result};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::*;

/// Sends `message` to the window once a folder has been picked. Until then the dialog lies above it and blocks it.
pub fn pick(owner: HWND, message: u32, title: &'static str) -> Receiver<PathBuf> {
    let (tx, rx) = channel();
    let window = owner.0 as usize;
    std::thread::spawn(move || {
        let owner = HWND(window as _);
        let Ok(folder) = ask(owner, title) else { return };
        let _ = tx.send(folder);
        unsafe { let _ = PostMessageW(Some(owner), message, WPARAM(0), LPARAM(0)); }
    });
    rx
}

/// Fails if the user cancels.
fn ask(owner: HWND, title: &str) -> Result<PathBuf> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        // Only real folders, no libraries or phones, because only those can be watched and written to.
        d.SetOptions(d.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
        d.SetTitle(&HSTRING::from(title))?;
        d.Show(Some(owner))?;
        let path = d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let text = path.to_string();
        CoTaskMemFree(Some(path.0.cast()));
        Ok(text.map_err(|_| Error::new("the name of the folder cannot be read"))?.into())
    }
}
