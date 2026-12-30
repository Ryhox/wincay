//! A keyboard shortcut in Windows: registers it, and says beforehand whether it can be used.
use crate::shortcut::Shortcut;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

const ID: i32 = 1;

/// Windows sends WM_HOTKEY only to the program that registered the keys first.
pub struct Hotkey { window: HWND, now: Option<Shortcut> }

impl Hotkey {
    pub fn new(window: HWND) -> Self { Self { window, now: None } }

    /// None: no shortcut. A game gets all keys, so there is none during full screen either.
    pub fn set(&mut self, new: Option<Shortcut>) {
        if new == self.now { return }
        if self.now.take().is_some() { unsafe { let _ = UnregisterHotKey(Some(self.window), ID); } }
        // If another program has it, it is tried again with the next change of the settings or of the windows.
        let Some(s) = new.filter(|s| !types(*s)) else { return };
        if register(self.window, s) { self.now = new; } else { journal::problem!("The shortcut of the timer does not work, because another program has it"); }
    }
}

impl Drop for Hotkey { fn drop(&mut self) { self.set(None); } }

fn register(window: HWND, s: Shortcut) -> bool {
    let held = [(s.ctrl, MOD_CONTROL), (s.alt, MOD_ALT), (s.shift, MOD_SHIFT), (s.win, MOD_WIN)].into_iter().filter(|h| h.0).fold(MOD_NOREPEAT, |all, h| all | h.1);
    unsafe { RegisterHotKey(Some(window), ID, held, s.key as u32) }.is_ok()
}

/// Windows cannot tell AltGr from Ctrl+Alt. A shortcut like Ctrl+Alt+E would take the euro sign away from many keyboards.
fn types(s: Shortcut) -> bool {
    if !(s.ctrl && s.alt) || s.win { return false }
    let mut held = [0u8; 256];
    for (on, key) in [(true, VK_CONTROL), (true, VK_MENU), (s.shift, VK_SHIFT)] { held[key.0 as usize] = if on { 0x80 } else { 0 }; }
    let mut text = [0u16; 8];
    unsafe {
        let layout = GetKeyboardLayout(0);
        // 4: leaves accents alone that somebody is typing right now.
        let n = ToUnicodeEx(s.key as u32, MapVirtualKeyExW(s.key as u32, MAPVK_VK_TO_VSC, Some(layout)), &held, &mut text, 4, Some(layout));
        // Below zero: an accent that waits for its letter. Keys below 32 are Ctrl+letter, not text.
        n < 0 || text[..n.max(0) as usize].iter().any(|&c| c >= 0x20)
    }
}

/// Why these keys cannot be used, in a few words. `window` has no shortcut of its own.
pub fn problem(window: HWND, s: Shortcut) -> Option<&'static str> {
    if types(s) { return Some("These keys type a character") }
    if !register(window, s) { return Some("Another program uses this") }
    unsafe { let _ = UnregisterHotKey(Some(window), ID); }
    None
}
