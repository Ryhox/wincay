//! Asks Explorer where the buttons on its taskbars are, the way a screen reader does. The hidden windows in `taskbar.rs` answer
//! at once, but they only know the icons roughly, and nothing about Widgets. Explorer may take long to answer, so this runs
//! on a thread of its own, which ends as soon as nothing changes any more.
use journal::Result;
use crate::taskbar::{self, Taskbar};
use kit::slot::{Bar, Pieces, pieces};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::FindWindowExW;
use windows::core::*;

/// Explorer moves its icons softly, so it is asked again after this time.
const AGAIN: Duration = Duration::from_millis(400);
/// It gets this long for an answer, in milliseconds.
const PATIENCE: u32 = 2000;

/// The handle of a taskbar, as a number, because handles cannot go to another thread.
type Key = isize;

#[derive(Default)]
struct Shared { bars: Vec<(Key, Bar)>, found: Vec<(Key, Pieces)>, busy: bool }

#[derive(Default)]
pub struct Buttons(Arc<Mutex<Shared>>);

impl Buttons {
    /// Asks if anything about the taskbars is different from last time. `tell` is called when the answer is a new one.
    pub fn look(&self, bars: &[Taskbar], tell: impl Fn() + Send + 'static) {
        let bars: Vec<_> = bars.iter().map(|b| (b.hwnd.0 as Key, b.bar)).collect();
        let mut s = self.0.lock().unwrap();
        if s.bars == bars { return }
        s.found.retain(|f| bars.iter().any(|b| b.0 == f.0));
        s.bars = bars;
        if s.busy { return }
        s.busy = true;
        let shared = self.0.clone();
        std::thread::spawn(move || {
            let uia = Reader::new().ok();
            let mut last = vec![];
            loop {
                let bars = shared.lock().unwrap().bars.clone();
                let found: Vec<_> = bars.iter().filter_map(|(key, bar)| Some((*key, uia.as_ref()?.read(HWND(*key as _), bar).ok()?))).collect();
                let new = { let mut s = shared.lock().unwrap(); let new = s.found != found; s.found.clone_from(&found); new };
                if new { tell(); }
                {
                    let mut s = shared.lock().unwrap();
                    // Two equal answers in a row: everything has come to rest.
                    if s.bars == bars && last == found { s.busy = false; return }
                }
                last = found;
                std::thread::sleep(AGAIN);
            }
        });
    }

    /// What is known for sure about this taskbar.
    pub fn on(&self, bar: HWND) -> Option<Pieces> { self.0.lock().unwrap().found.iter().find(|f| f.0 == bar.0 as Key).map(|f| f.1) }
}

struct Reader { uia: IUIAutomation, wanted: IUIAutomationCondition, cache: IUIAutomationCacheRequest, _com: Com }

/// Leaves COM when the thread ends, after everything else is gone.
struct Com;

impl Drop for Com { fn drop(&mut self) { unsafe { CoUninitialize() } } }

impl Reader {
    fn new() -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let _com = Com;
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            if let Ok(u) = uia.cast::<IUIAutomation2>() { u.SetConnectionTimeout(PATIENCE)?; u.SetTransactionTimeout(PATIENCE)?; }
            let wanted = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ButtonControlTypeId.0))?;
            // Everything comes with the first answer, so Explorer is asked once and not once for each button.
            let cache = uia.CreateCacheRequest()?;
            cache.AddProperty(UIA_BoundingRectanglePropertyId)?;
            cache.SetAutomationElementMode(AutomationElementMode_None)?;
            Ok(Self { uia, wanted, cache, _com })
        }
    }

    fn read(&self, taskbar: HWND, bar: &Bar) -> Result<Pieces> {
        let start = bar.start.ok_or(E_FAIL)?;
        unsafe {
            // What Explorer draws is in a window of its own. The one beside it are our cards, which need not be asked.
            let from = FindWindowExW(Some(taskbar), None, w!("Windows.UI.Composition.DesktopWindowContentBridge"), None).unwrap_or(taskbar);
            let all = self.uia.ElementFromHandle(from)?.FindAllBuildCache(TreeScope_Descendants, &self.wanted, &self.cache)?;
            let buttons: Vec<_> = (0..all.Length()?).filter_map(|i| all.GetElement(i).ok()?.CachedBoundingRectangle().ok()).filter(|r| r.right > r.left).map(|r| (r.left, r.right)).collect();
            if buttons.is_empty() { return Err(E_FAIL.into()) }
            Ok(pieces(&buttons, start, taskbar::programs(taskbar).map(|r| r.left), bar.scale))
        }
    }
}
