//! The programs that are running, and what they say about themselves.
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId};
use windows::core::*;

/// Something Windows gave us, closed in the end. Can be used from every thread.
pub struct Handle(pub HANDLE);
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}
impl Drop for Handle { fn drop(&mut self) { unsafe { let _ = CloseHandle(self.0); } } }

pub struct Running { pub pid: u32, pub parent: u32,
    /// Only the name of its file.
    pub name: String }

pub fn running() -> Vec<Running> {
    let mut all = vec![];
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).map(Handle) else { return all };
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list.0, &mut p).is_ok();
        while more {
            let n = p.szExeFile.iter().position(|c| *c == 0).unwrap_or(p.szExeFile.len());
            all.push(Running { pid: p.th32ProcessID, parent: p.th32ParentProcessID, name: String::from_utf16_lossy(&p.szExeFile[..n]) });
            more = Process32NextW(list.0, &mut p).is_ok();
        }
    }
    all
}

/// The process that shows the desktop and the taskbar.
pub fn shell() -> Option<u32> {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetShellWindow(), Some(&mut pid)); }
    (pid != 0).then_some(pid)
}

/// Opens a program for no more than its name and its counters.
pub fn open(pid: u32) -> Option<Handle> { unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, pid).ok().map(Handle) } }

/// The file a program was started from.
pub fn file(p: &Handle) -> Option<PathBuf> {
    let (mut path, mut n) = (vec![0u16; 1024], 1024);
    unsafe { QueryFullProcessImageNameW(p.0, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut n).ok()?; }
    Some(OsString::from_wide(&path[..n as usize]).into())
}

/// What its makers wrote into a program: "FileDescription" is its name, "CompanyName" theirs.
pub fn says(exe: &Path, what: &str) -> Option<String> {
    let path = HSTRING::from(exe);
    unsafe {
        let n = GetFileVersionInfoSizeW(&path, None);
        if n == 0 { return None }
        let mut data = vec![0u8; n as usize];
        GetFileVersionInfoW(&path, None, n, data.as_mut_ptr().cast()).ok()?;
        let ask = |what: &str| {
            let (mut at, mut len) = (std::ptr::null_mut(), 0);
            (VerQueryValueW(data.as_ptr().cast(), &HSTRING::from(what), &mut at, &mut len).as_bool() && len > 0).then_some((at, len as usize))
        };
        let (at, _) = ask(r"\VarFileInfo\Translation").filter(|l| l.1 >= 4)?;
        let [language, letters] = *at.cast::<[u16; 2]>();
        let (at, len) = ask(&format!(r"\StringFileInfo\{language:04x}{letters:04x}\{what}"))?;
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(at.cast::<u16>(), len));
        Some(text.trim_end_matches('\0').trim().to_string()).filter(|t| !t.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_this_program() {
        let me = std::process::id();
        assert!(running().iter().any(|p| p.pid == me && p.parent != 0));
        assert_eq!(file(&open(me).unwrap()).unwrap(), std::env::current_exe().unwrap());
        assert!(says(Path::new(r"C:\Windows\explorer.exe"), "CompanyName").is_some());
        assert_eq!(says(Path::new("nothing.exe"), "CompanyName"), None);
    }
}
