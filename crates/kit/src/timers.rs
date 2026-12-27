//! Timers of a window, handed out in ranges, so that every part of a card can count from 0.
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

/// The timers from `first` on. The window hands their messages to whoever owns the range.
#[derive(Clone, Copy)]
pub struct Timers { pub window: HWND, pub first: usize }

impl Timers {
    pub fn from(self, n: usize) -> Self { Self { first: self.first + n, ..self } }
    pub fn set(&self, id: usize, ms: u32) { unsafe { SetTimer(Some(self.window), self.first + id, ms, None); } }
    pub fn stop(&self, id: usize) { unsafe { let _ = KillTimer(Some(self.window), self.first + id); } }
}
