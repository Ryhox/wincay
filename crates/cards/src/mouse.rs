//! Turns the mouse messages of our windows into what the cards understand.
use kit::stack::Pointer;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The input that is being handled comes from a mouse, touchpad, pen or finger, and not from another program.
pub fn from_a_device() -> bool {
    let mut from = INPUT_MESSAGE_SOURCE::default();
    unsafe { GetCurrentInputMessageSource(&mut from).is_ok() && from.originId == IMO_HARDWARE }
}

/// How far the wheel was turned, up is positive.
pub fn wheel(w: WPARAM) -> f32 { (w.0 >> 16) as u16 as i16 as f32 / WHEEL_DELTA as f32 }

#[derive(Default)]
pub struct Mouse { inside: bool }

impl Mouse {
    /// `from`: how far from the upper left corner of the window counting begins. After WM_LBUTTONUP the caller has to let go
    /// of the mouse, but only once the click is done, because that sends WM_CAPTURECHANGED.
    pub fn read(&mut self, h: HWND, m: u32, l: LPARAM, scale: f32, from: (f32, f32)) -> Option<Pointer> {
        let (x, y) = ((l.0 & 0xffff) as i16 as f32 / scale - from.0, (l.0 >> 16 & 0xffff) as i16 as f32 / scale - from.1);
        Some(match m {
            WM_MOUSEMOVE => {
                if !std::mem::replace(&mut self.inside, true) {
                    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                    unsafe { let _ = TrackMouseEvent(&mut t); }
                }
                Pointer::Move(x, y)
            }
            WM_MOUSELEAVE | WM_CAPTURECHANGED => { self.inside = false; Pointer::Leave }
            // The mouse may leave the window while something is being pulled.
            WM_LBUTTONDOWN => { unsafe { SetCapture(h); } Pointer::Down(x, y) }
            WM_LBUTTONUP => Pointer::Up(x, y),
            WM_MBUTTONUP => Pointer::Middle,
            _ => return None,
        })
    }
}
