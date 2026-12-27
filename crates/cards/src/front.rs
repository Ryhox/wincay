//! Brings the window of another program to the front: the terminal Claude is running in, or the app the music
//! comes from. Always on a thread of its own, because another program may take a moment to answer.
use windows::Win32::Foundation::*;
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// PKEY_AppUserModel_ID: which program a window belongs to on the taskbar.
const APP_ID: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };

/// A terminal's window belongs to a program that started the one we know, so this goes up from one to the next
/// until one of them has a window.
pub fn terminal(pid: u32) {
    std::thread::spawn(move || {
        let all = windows_in_front();
        if let Some(h) = up(pid).find_map(|p| all.iter().copied().find(|h| owner(*h) == p)) { show(h); }
    });
}

/// `app` is what Windows calls the player, for example "Spotify.exe" or "Chrome".
pub fn player(app: String, title: String) {
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let mut own: Vec<HWND> = windows_in_front().into_iter().filter(|h| belongs(*h, &app)).collect();
        // Of several browser windows, the one that shows the song. Otherwise the one that was used last.
        own.sort_by_key(|h| !text(*h).to_lowercase().contains(&title.to_lowercase()));
        match own.first() {
            Some(h) => show(*h),
            // It plays without a window, like Spotify in the notification area. Starting it again brings it back.
            None => { ShellExecuteW(None, w!("open"), &HSTRING::from(format!("shell:AppsFolder\\{app}")), None, None, SW_SHOWNORMAL); }
        }
    });
}

fn show(h: HWND) {
    unsafe {
        if IsIconic(h).as_bool() { let _ = ShowWindowAsync(h, SW_RESTORE); }
        let _ = SetForegroundWindow(h);
    }
}

/// Every main window a user can see, the one in front first.
fn windows_in_front() -> Vec<HWND> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        // Safe: this is the list below, which outlives the call.
        unsafe { if IsWindowVisible(h).as_bool() && GetWindow(h, GW_OWNER).is_err() && GetWindowTextLengthW(h) > 0 { (*(l.0 as *mut Vec<HWND>)).push(h); } }
        true.into()
    }
    let mut all: Vec<HWND> = vec![];
    unsafe { let _ = EnumWindows(Some(each), LPARAM(&raw mut all as isize)); }
    all
}

fn owner(h: HWND) -> u32 { let mut p = 0; unsafe { GetWindowThreadProcessId(h, Some(&mut p)); } p }

fn text(h: HWND) -> String { let mut b = [0u16; 512]; let n = unsafe { GetWindowTextW(h, &mut b) }; String::from_utf16_lossy(&b[..n.max(0) as usize]) }

fn belongs(h: HWND, app: &str) -> bool {
    let window = unsafe { SHGetPropertyStoreForWindow::<IPropertyStore>(h).and_then(|s| s.GetValue(&APP_ID)) }.map(|v| v.to_string()).unwrap_or_default();
    let (packaged, file) = program(owner(h));
    same(app, &window, &packaged, &file)
}

/// Compares what Windows says about the player with the name of a window, a package and a program file.
fn same(app: &str, window: &str, packaged: &str, file: &str) -> bool {
    let is = |s: &str| !s.is_empty() && s.eq_ignore_ascii_case(app);
    // Browsers give the windows of every profile a name of their own, like "Chrome.UserData.Profile1".
    let profile = window.get(..app.len()).is_some_and(|w| w.eq_ignore_ascii_case(app)) && window[app.len()..].starts_with('.');
    let stem = |s: &str| s.to_lowercase().trim_end_matches(".exe").to_string();
    !app.is_empty() && (is(window) || is(packaged) || is(file) || profile || !file.is_empty() && stem(file) == stem(app.rsplit(['\\', '/']).next().unwrap_or(app)))
}

/// The package name and the file name of a program.
fn program(pid: u32) -> (String, String) {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return Default::default() };
        let (mut id, mut n) = ([0u16; 256], 256u32);
        let id = if GetApplicationUserModelId(p, &mut n, Some(PWSTR(id.as_mut_ptr()))) == ERROR_SUCCESS { String::from_utf16_lossy(&id[..(n as usize).saturating_sub(1)]) } else { String::new() };
        let (mut path, mut n) = ([0u16; 1024], 1024u32);
        let path = if QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut n).is_ok() { String::from_utf16_lossy(&path[..n as usize]) } else { String::new() };
        let _ = CloseHandle(p);
        (id, path.rsplit('\\').next().unwrap_or_default().into())
    }
}

/// The program itself, the one that started it, and so on. Explorer starts everything, so it ends there.
fn up(pid: u32) -> impl Iterator<Item = u32> {
    let mut all = vec![];
    unsafe {
        if let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut more = Process32FirstW(list, &mut p).is_ok();
            while more {
                let name = String::from_utf16_lossy(&p.szExeFile[..p.szExeFile.iter().position(|c| *c == 0).unwrap_or(0)]);
                if !name.eq_ignore_ascii_case("explorer.exe") { all.push((p.th32ProcessID, p.th32ParentProcessID)); }
                more = Process32NextW(list, &mut p).is_ok();
            }
            let _ = CloseHandle(list);
        }
    }
    let known = move |pid: u32| all.iter().find(|p| p.0 == pid).copied();
    let mut next = known(pid);
    // Windows gives numbers out again, so a chain could in theory lead back to itself.
    std::iter::from_fn(move || { let (me, parent) = next?; next = known(parent).filter(|p| p.0 != me); Some(me) }).take(16)
}

#[cfg(test)]
mod tests {
    use super::same;

    #[test]
    fn finds_the_player_by_any_of_its_names() {
        for (app, window, packaged, file) in [
            ("Spotify.exe", "", "", "Spotify.exe"), ("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "", "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "Spotify.exe"),
            ("Chrome", "Chrome", "", "chrome.exe"), ("Chrome", "Chrome.UserData.Profile1", "", "chrome.exe"), ("MSEdge", "MSEdge", "", "msedge.exe"),
            ("308046B0AF4A39CB", "308046B0AF4A39CB", "", "firefox.exe"), ("vlc", "", "", "vlc.exe"),
        ] { assert!(same(app, window, packaged, file), "{app}"); }
        for (app, window, file) in [("Chrome", "ChromeRemoteDesktop", "remoting.exe"), ("Spotify.exe", "", "explorer.exe"), ("", "", "notepad.exe"), ("Chrome", "", "")] { assert!(!same(app, window, "", file), "{app} {window}"); }
    }
}
