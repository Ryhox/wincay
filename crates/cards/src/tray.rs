//! The icon in the notification area: always there, so the program is easy to find and to quit.
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

#[derive(Clone, Copy, PartialEq)]
pub enum Choice { Settings, Pause, Quit }

pub struct Tray { data: NOTIFYICONDATAW }

impl Tray {
    pub fn new(window: HWND, message: u32, light: bool) -> Self {
        let mut data = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: window, uID: 1, uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP, uCallbackMessage: message, ..Default::default() };
        for (to, from) in data.szTip.iter_mut().zip("Wincay".encode_utf16()) { *to = from; }
        let mut t = Self { data };
        t.color(light);
        t
    }

    /// Also needed after Explorer restarted, because it forgets all icons.
    pub fn add(&mut self) {
        self.data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        unsafe {
            if !Shell_NotifyIconW(NIM_ADD, &self.data).as_bool() { let _ = Shell_NotifyIconW(NIM_MODIFY, &self.data); }
            let _ = Shell_NotifyIconW(NIM_SETVERSION, &self.data);
        }
    }

    pub fn color(&mut self, light: bool) {
        let old = std::mem::replace(&mut self.data.hIcon, icon(if light { 0x1A } else { 0xF0 }).unwrap_or_default());
        let job = Job(self.data, old);
        // This waits for Explorer, which may itself be waiting for our window thread (see guard.rs).
        std::thread::spawn(move || {
            let Job(data, old) = { job };
            unsafe {
                let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
                if !old.is_invalid() { let _ = DestroyIcon(old); }
            }
        });
    }
}

/// Icon and window handles are plain numbers that any thread may use.
struct Job(NOTIFYICONDATAW, HICON);
unsafe impl Send for Job {}

impl Drop for Tray {
    fn drop(&mut self) { unsafe { let _ = Shell_NotifyIconW(NIM_DELETE, &self.data); let _ = DestroyIcon(self.data.hIcon); } }
}

/// Runs its own message loop, so nothing of the app may be borrowed while it is open.
pub fn menu(window: HWND, at: POINT, paused: bool) -> Option<Choice> {
    unsafe {
        let m = CreatePopupMenu().ok()?;
        let _ = AppendMenuW(m, MF_STRING, 1, w!("Settings"));
        let _ = AppendMenuW(m, MF_STRING, 2, if paused { w!("Show cards") } else { w!("Hide cards") });
        let _ = AppendMenuW(m, MF_STRING, 3, w!("Quit"));
        // The bold entry is what a click on the icon does.
        let _ = SetMenuDefaultItem(m, 1, 0);
        // Without this the menu would stay open when clicking elsewhere.
        let _ = SetForegroundWindow(window);
        let picked = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON, at.x, at.y, None, window, None);
        let _ = DestroyMenu(m);
        match picked.0 { 1 => Some(Choice::Settings), 2 => Some(Choice::Pause), 3 => Some(Choice::Quit), _ => None }
    }
}

/// Placeholder until the real icon exists: two stacked cards, drawn from their outlines.
fn icon(grey: u8) -> Result<HICON> {
    const N: usize = 32;
    let inside = |x: f32, y: f32, (l, t, r, b): (f32, f32, f32, f32), radius: f32| {
        let (dx, dy) = ((l + radius - x).max(x - r + radius).max(0.0), (t + radius - y).max(y - b + radius).max(0.0));
        x >= l && x <= r && y >= t && y <= b && dx * dx + dy * dy <= radius * radius
    };
    let mut px = vec![0u8; N * N * 4];
    for (i, p) in px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let hits = (0..16).filter(|s| {
            let (x, y) = ((i % N) as f32 + (s % 4) as f32 / 4.0 + 0.125, (i / N) as f32 + (s / 4) as f32 / 4.0 + 0.125);
            inside(x, y, (3.0, 12.0, 29.0, 28.0), 4.0) || inside(x, y, (7.0, 5.0, 25.0, 9.0), 2.0)
        }).count();
        p.copy_from_slice(&[grey, grey, grey, (hits * 255 / 16) as u8]);
    }
    unsafe {
        let color = CreateBitmap(N as i32, N as i32, 1, 32, Some(px.as_ptr().cast()));
        let mask = CreateBitmap(N as i32, N as i32, 1, 1, Some([0u8; N * N / 8].as_ptr().cast()));
        let icon = CreateIconIndirect(&ICONINFO { fIcon: true.into(), hbmMask: mask, hbmColor: color, ..Default::default() });
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon
    }
}
