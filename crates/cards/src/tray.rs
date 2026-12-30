//! The icon in the notification area: always there, so the program is easy to find and to quit.
use journal::Result;
use kit::stack::Which;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

#[derive(Clone, Copy, PartialEq)]
pub enum Choice { Settings,
    /// The window that belongs to this card.
    Open(Which), Pause, Quit }

/// The numbers of the entries for cards begin here.
const FIRST: usize = 10;

pub struct Tray { data: NOTIFYICONDATAW }

impl Tray {
    pub fn new(window: HWND, message: u32) -> Self {
        let mut data = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: window, uID: 1, uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP, uCallbackMessage: message, ..Default::default() };
        for (to, from) in data.szTip.iter_mut().zip("Wincay".encode_utf16()) { *to = from; }
        data.hIcon = icon().unwrap_or_default();
        Self { data }
    }

    /// Also needed after Explorer restarted, because it forgets all icons.
    pub fn add(&mut self) {
        self.data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        unsafe {
            if !Shell_NotifyIconW(NIM_ADD, &self.data).as_bool() { let _ = Shell_NotifyIconW(NIM_MODIFY, &self.data); }
            let _ = Shell_NotifyIconW(NIM_SETVERSION, &self.data);
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) { unsafe { let _ = Shell_NotifyIconW(NIM_DELETE, &self.data); let _ = DestroyIcon(self.data.hIcon); } }
}

/// Runs its own message loop, so nothing of the app may be borrowed while it is open.
/// `offers`: the cards whose window can be opened here.
pub fn menu(window: HWND, at: POINT, paused: bool, offers: &[Which]) -> Option<Choice> {
    unsafe {
        let m = CreatePopupMenu().ok()?;
        let _ = AppendMenuW(m, MF_STRING, 1, w!("Settings"));
        for w in offers { let _ = AppendMenuW(m, MF_STRING, FIRST + *w as usize, match w { Which::Timer => w!("Timer"), Which::Phone => w!("Phone"), _ => w!("Downloads") }); }
        let _ = AppendMenuW(m, MF_STRING, 2, if paused { w!("Show cards") } else { w!("Hide cards") });
        let _ = AppendMenuW(m, MF_STRING, 3, w!("Quit"));
        // The bold entry is what a click on the icon does.
        let _ = SetMenuDefaultItem(m, 1, 0);
        // Without this the menu would stay open when clicking elsewhere.
        let _ = SetForegroundWindow(window);
        let picked = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON, at.x, at.y, None, window, None);
        let _ = DestroyMenu(m);
        match picked.0 { 1 => Some(Choice::Settings), 2 => Some(Choice::Pause), 3 => Some(Choice::Quit), n => Which::ALL.into_iter().find(|w| FIRST + *w as usize == n as usize).map(Choice::Open) }
    }
}

/// The icon of the program itself, in the size of the notification area.
fn icon() -> Result<HICON> {
    unsafe {
        let program = GetModuleHandleW(None)?.into();
        Ok(LoadImageW(Some(program), PCWSTR(1 as _), IMAGE_ICON, GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON), LR_DEFAULTCOLOR).map(|h| HICON(h.0))?)
    }
}
