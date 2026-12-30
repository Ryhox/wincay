//! A text field while it is being typed in. Windows' own control, so input methods, the clipboard and screen
//! readers simply work. It exists only as long as someone types.
use journal::Result;
use std::cell::Cell;
use windows::UI::Color;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Accessibility::{CAccPropServices, IAccPropServices, Name_Property_GUID};
use windows::Win32::UI::Controls::EM_SETSEL;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// Sent to the window for keys that belong to it: Enter, Escape, Tab, up and down. WPARAM is the key, LPARAM the field.
pub const M_KEY: u32 = WM_APP + 10;
/// The field lost the keyboard. LPARAM is the field.
pub const M_LEFT: u32 = WM_APP + 11;

pub struct Edit { pub hwnd: HWND, font: HFONT, back: HBRUSH }

thread_local! {
    /// Text, paper and the brush for it. Apart from the field itself, because Windows already asks while the
    /// field is being made, and a white flash would be the answer.
    static COLORS: Cell<(COLORREF, COLORREF, HBRUSH)> = const { Cell::new((COLORREF(0), COLORREF(0), HBRUSH(std::ptr::null_mut()))) };
}

fn gdi(c: Color) -> COLORREF { COLORREF(c.R as u32 | (c.G as u32) << 8 | (c.B as u32) << 16) }

impl Edit {
    /// `place` is the box around it: left, top, width and height in DIP of the window. It takes the keyboard at once,
    /// but it is not seen before `show`. `paper` has to be opaque.
    pub fn open(parent: HWND, (x, y, w, h): (f32, f32, f32, f32), scale: f32, (ink, paper): (Color, Color), text: &str, name: &str) -> Result<Self> {
        let px = |v: f32| (v * scale).round() as i32;
        unsafe {
            let (ink, paper) = (gdi(ink), gdi(paper));
            let back = CreateSolidBrush(paper);
            COLORS.set((ink, paper, back));
            // Layered, because the window itself has no picture of its own that a child could draw into.
            let hwnd = CreateWindowExW(WS_EX_LAYERED, w!("EDIT"), &HSTRING::from(text), WS_CHILD | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                px(x + 9.0), px(y + (h - 20.0) / 2.0), px(w - 18.0), px(20.0), Some(parent), None, None, None)?;
            SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA)?;
            let mut f = LOGFONTW { lfHeight: -px(14.0), lfWeight: 400, lfQuality: CLEARTYPE_QUALITY, ..Default::default() };
            for (to, c) in f.lfFaceName.iter_mut().zip("Segoe UI Variable Text".encode_utf16()) { *to = c; }
            let font = CreateFontIndirectW(&f);
            SendMessageW(hwnd, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(0)));
            let _ = SetWindowSubclass(hwnd, Some(keys), 1, 0);
            // What a screen reader says when the field gets the keyboard.
            if let Ok(names) = CoCreateInstance::<_, IAccPropServices>(&CAccPropServices, None, CLSCTX_INPROC_SERVER) {
                let _ = names.SetHwndPropStr(hwnd, OBJID_CLIENT.0 as u32, CHILDID_SELF, Name_Property_GUID, &HSTRING::from(name));
            }
            let e = Self { hwnd, font, back };
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetFocus(Some(hwnd));
            SendMessageW(hwnd, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
            Ok(e)
        }
    }

    pub fn text(&self) -> String {
        let mut t = [0u16; 256];
        let n = unsafe { GetWindowTextW(self.hwnd, &mut t) } as usize;
        String::from_utf16_lossy(&t[..n])
    }

    pub fn show(&self) { unsafe { let _ = SetLayeredWindowAttributes(self.hwnd, COLORREF(0), 255, LWA_ALPHA); } }
}

/// Answers WM_CTLCOLOREDIT.
pub fn colors(dc: HDC) -> LRESULT {
    let (ink, paper, back) = COLORS.get();
    unsafe { SetTextColor(dc, ink); SetBkColor(dc, paper); }
    LRESULT(back.0 as isize)
}

impl Drop for Edit {
    fn drop(&mut self) {
        unsafe {
            let _ = RemoveWindowSubclass(self.hwnd, Some(keys), 1);
            let _ = DestroyWindow(self.hwnd);
            let _ = DeleteObject(self.font.into());
            let _ = DeleteObject(self.back.into());
        }
    }
}

unsafe extern "system" fn keys(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    unsafe {
        let ours = matches!(VIRTUAL_KEY(w.0 as u16), VK_RETURN | VK_ESCAPE | VK_TAB | VK_UP | VK_DOWN);
        let to = |message| { if let Ok(p) = GetParent(h) { let _ = PostMessageW(Some(p), message, w, LPARAM(h.0 as isize)); } };
        match m {
            WM_KEYDOWN if ours => { to(M_KEY); return LRESULT(0) }
            // Without this, Windows beeps for Enter, Escape and Tab.
            WM_CHAR if matches!(w.0, 9 | 13 | 27) => return LRESULT(0),
            WM_KILLFOCUS => to(M_LEFT),
            _ => {}
        }
        DefSubclassProc(h, m, w, l)
    }
}
