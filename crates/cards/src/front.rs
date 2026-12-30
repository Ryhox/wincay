//! Brings the window of another program to the front: the terminal Claude is running in, the app the music comes from,
//! or whatever opens a file. Always on a thread of its own, because another program may take a moment to answer.
use journal::Result;
use kit::loads::Home;
use kit::programs;
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// PKEY_AppUserModel_ID: which program a window belongs to on the taskbar.
const APP_ID: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };

/// PKEY_Link_TargetParsingPath: the file behind an entry of the start menu.
const TARGET: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xB9B4B3FC_2B51_4A42_B5D8_324146AFCF25), pid: 2 };

/// A terminal's window belongs to a program that started the one we know, so this goes up from one to the next
/// until one of them has a window.
pub fn terminal(pid: u32) {
    std::thread::spawn(move || {
        let all = windows_in_front();
        if let Some(h) = up(pid).find_map(|p| all.iter().copied().find(|h| owner(*h) == p)) { show(h); }
    });
}

/// To the program that loads something, because only that one can pause or stop it. Browsers show their list of downloads.
pub fn download(Home { pid, exe }: Home) {
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let all = windows_in_front();
        // Many programs load with a second one that has no window, but both are from the same makers.
        let maker = maker(&exe);
        let own = up(pid).find_map(|p| all.iter().copied().find(|h| owner(*h) == p));
        match own.or_else(|| all.iter().copied().find(|h| maker.is_some() && file(owner(*h)).and_then(|f| self::maker(&f)) == maker)) {
            Some(h) => { show(h); if is_browser(&exe) { show_list(h); } }
            None => start_again(&exe),
        }
    });
}

fn file(pid: u32) -> Option<PathBuf> { programs::file(&programs::open(pid)?) }

/// Who made a program. None if it is part of Windows, because that has too many windows of its own.
fn maker(exe: &Path) -> Option<String> {
    let windows = programs::shell().and_then(file).and_then(|f| programs::says(&f, "CompanyName"));
    programs::says(exe, "CompanyName").filter(|m| windows.as_ref() != Some(m))
}

/// Every browser tells Windows that it is one.
fn is_browser(exe: &Path) -> bool {
    let exe = exe.to_string_lossy().to_lowercase();
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().any(|root| {
        let all = w!(r"SOFTWARE\Clients\StartMenuInternet");
        let mut key = HKEY::default();
        if unsafe { RegOpenKeyExW(root, all, None, KEY_READ, &mut key) }.is_err() { return false }
        let found = (0..).map_while(|i| {
            let (mut name, mut n) = ([0u16; 256], 256);
            unsafe { RegEnumKeyExW(key, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, None, None) }.ok().ok()?;
            let (path, mut command, mut size) = (format!(r"{}\shell\open\command", String::from_utf16_lossy(&name[..n as usize])), [0u16; 1024], 2048);
            let read = unsafe { RegGetValueW(key, &HSTRING::from(path), None, RRF_RT_REG_SZ, None, Some(command.as_mut_ptr().cast()), Some(&mut size)) };
            Some(read.is_ok() && String::from_utf16_lossy(&command[..size as usize / 2]).to_lowercase().contains(&exe))
        }).any(|is| is);
        unsafe { let _ = RegCloseKey(key); }
        found
    })
}

/// Presses Ctrl+J, which opens the list of downloads in every browser. Only once its window is really in front, so that
/// no other program gets it, and not together with keys the user is holding.
fn show_list(browser: HWND) {
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(25));
        let held = [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN].iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0);
        if unsafe { GetForegroundWindow() } != browser || held { continue }
        let key = |k, up| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: k, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } } };
        unsafe { SendInput(&[key(VK_CONTROL, false), key(VK_J, false), key(VK_J, true), key(VK_CONTROL, true)], size_of::<INPUT>() as i32); }
        return
    }
}

/// It has no window at the moment, for example because it sits beside the clock. Programs come back when they are started
/// once more, but only those that are in the start menu are meant to be started by hand.
fn start_again(exe: &Path) {
    let found = || -> Result<Option<String>> {
        unsafe {
            let menu: IShellItem = SHCreateItemFromParsingName(w!("shell:AppsFolder"), None)?;
            let all: IEnumShellItems = menu.BindToHandler(None, &BHID_EnumItems)?;
            loop {
                let mut one = [None];
                all.Next(&mut one, None)?;
                let [Some(item)] = one else { return Ok(None) };
                let text = |p: PWSTR| { let t = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0.cast())); t };
                let target = item.cast::<IShellItem2>()?.GetString(&TARGET).map(text).unwrap_or_default();
                if target.eq_ignore_ascii_case(&exe.to_string_lossy()) { return Ok(Some(text(item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING)?))) }
            }
        }
    };
    if let Ok(Some(app)) = found() { unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(format!("shell:AppsFolder\\{app}")), None, None, SW_SHOWNORMAL); } }
}

/// `app` is what Windows calls the player: the name of its file, of its package, or one it has chosen itself.
pub fn player(app: String, title: String) {
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let mut own: Vec<HWND> = windows_in_front().into_iter().filter(|h| belongs(*h, &app)).collect();
        // Of several browser windows, the one that shows the song. Otherwise the one that was used last.
        own.sort_by_key(|h| !text(*h).to_lowercase().contains(&title.to_lowercase()));
        match own.first() {
            Some(h) => show(*h),
            // It plays without a window, for example beside the clock. Starting it again brings it back.
            None => { ShellExecuteW(None, w!("open"), &HSTRING::from(format!("shell:AppsFolder\\{app}")), None, None, SW_SHOWNORMAL); }
        }
    });
}

/// Like a double click in Explorer. So Windows still warns about programs from the internet.
pub fn open(file: PathBuf) {
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        ShellExecuteW(None, None, &HSTRING::from(file.as_path()), None, None, SW_SHOWNORMAL);
    });
}

/// Opens the folder a file is in, and marks the file there.
pub fn in_folder(file: PathBuf) {
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let mut item = std::ptr::null_mut();
        if SHParseDisplayName(&HSTRING::from(file.as_path()), None, &mut item, 0, None).is_err() { return }
        let _ = SHOpenFolderAndSelectItems(item, None, 0);
        ILFree(Some(item));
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
    // Browsers give the windows of every profile a name of their own, which begins with that of the browser.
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

/// The program itself, the one that started it, and so on. The desktop starts everything, so it ends there.
fn up(pid: u32) -> impl Iterator<Item = u32> {
    let shell = programs::shell();
    let all: Vec<_> = programs::running().into_iter().filter(|p| shell != Some(p.pid)).map(|p| (p.pid, p.parent)).collect();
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
