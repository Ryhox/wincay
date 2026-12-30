//! Files that the user drags onto the cards. Windows asks the window below the mouse, on the thread of that window. What is
//! being dragged only the program it comes from can say, and that may take its time. Our window thread must never wait for
//! anybody (see guard.rs), so it only says yes, and a thread that lives as long as the drag does the asking.
use journal::Result;
use kit::exchange::MOST;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::core::*;

/// What the user is doing with files of another program.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Drag<T> {
    #[default]
    None,
    /// They hold so many of them over the cards, or have let go of them and we are still looking at them.
    Over(usize),
    /// They have let go of them here.
    Dropped(Vec<T>),
}

struct State<T> {
    /// Tells one drag from the next, because an answer may come late.
    turn: u32,
    /// Nobody has answered yet: None.
    count: Option<usize>,
    /// We have not looked at them yet: None.
    files: Option<Vec<T>>,
    over: bool,
    dropped: bool,
}

impl<T> Default for State<T> { fn default() -> Self { Self { turn: 0, count: None, files: None, over: false, dropped: false } } }

struct Shared<T> { state: Mutex<State<T>>, closed: AtomicBool, read: fn(Vec<PathBuf>) -> Vec<T>, tell: Box<dyn Fn() + Send + Sync> }

/// A window that takes files.
pub struct Landing<T: Clone + Send + 'static> { hwnd: HWND, shared: Arc<Shared<T>> }

impl<T: Clone + Send + 'static> Landing<T> {
    /// `read` looks at the files, and `tell` is called whenever `drag` has something new. Both on another thread, or here.
    pub fn new(hwnd: HWND, read: fn(Vec<PathBuf>) -> Vec<T>, tell: impl Fn() + Send + Sync + 'static) -> Result<Self> {
        let shared = Arc::new(Shared { state: Mutex::default(), closed: AtomicBool::new(false), read, tell: Box::new(tell) });
        let target: IDropTarget = Target(shared.clone()).into();
        // Whoever drops it has to call the opposite as often.
        unsafe { OleInitialize(None)?; RegisterDragDrop(hwnd, &target).inspect_err(|_| OleUninitialize())?; }
        Ok(Self { hwnd, shared })
    }

    /// What is happening now. A drop is told once.
    pub fn drag(&self) -> Drag<T> {
        let mut s = self.shared.state.lock().unwrap();
        if s.dropped && let Some(files) = s.files.take() { (s.dropped, s.count) = (false, None); return if files.is_empty() { Drag::None } else { Drag::Dropped(files) } }
        s.count.filter(|n| *n > 0 && (s.over || s.dropped)).map_or(Drag::None, Drag::Over)
    }

    /// Takes nothing for now, because the files come from here.
    pub fn close(&self, on: bool) { self.shared.closed.store(on, Ordering::Relaxed); }
}

impl<T: Clone + Send + 'static> Drop for Landing<T> { fn drop(&mut self) { unsafe { let _ = RevokeDragDrop(self.hwnd); OleUninitialize(); } } }

/// We only remember where the files are. But "move" would let the other program delete them, so it is never an answer.
fn answer(allowed: DROPEFFECT, takes: bool) -> DROPEFFECT {
    [DROPEFFECT_COPY, DROPEFFECT_LINK].into_iter().find(|e| takes && allowed.contains(*e)).unwrap_or(DROPEFFECT_NONE)
}

fn dragged() -> FORMATETC { FORMATETC { cfFormat: CF_HDROP.0, dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32, ..Default::default() } }

/// The files in there. Waits for the program they come from.
fn files(data: &IDataObject) -> Vec<PathBuf> {
    unsafe {
        let Ok(mut medium) = data.GetData(&dragged()) else { return vec![] };
        let drop = HDROP(medium.u.hGlobal.0);
        let all = (0..DragQueryFileW(drop, u32::MAX, None)).map(|i| {
            let mut name = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
            let n = DragQueryFileW(drop, i, Some(&mut name)) as usize;
            PathBuf::from(std::ffi::OsString::from_wide(&name[..n]))
        }).collect();
        ReleaseStgMedium(&mut medium);
        all
    }
}

#[implement(IDropTarget, Agile = false)]
struct Target<T: Clone + Send + 'static>(Arc<Shared<T>>);

impl<T: Clone + Send + 'static> Target_Impl<T> {
    fn say(&self, effect: *mut DROPEFFECT) { unsafe { *effect = answer(*effect, self.0.state.lock().unwrap().count.is_none_or(|n| (1..=MOST).contains(&n))); } }
}

impl<T: Clone + Send + 'static> IDropTarget_Impl for Target_Impl<T> {
    fn DragEnter(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        let closed = self.0.closed.load(Ordering::Relaxed);
        let turn = { let mut s = self.0.state.lock().unwrap(); *s = State { turn: s.turn + 1, over: true, count: closed.then_some(0), ..State::default() }; s.turn };
        if closed { self.say(effect); return Ok(()) }
        let (shared, data) = (self.0.clone(), AgileReference::new(data.ok()?)?);
        std::thread::spawn(move || {
            unsafe { if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() { return } }
            let all = data.resolve().map(|d| files(&d)).unwrap_or_default();
            drop(data);
            let count = all.len();
            { let mut s = shared.state.lock().unwrap(); if s.turn != turn { return } s.count = Some(count); }
            (shared.tell)();
            if count > MOST { return }
            let all = (shared.read)(all);
            { let mut s = shared.state.lock().unwrap(); if s.turn != turn { return } s.files = Some(all); if !s.dropped { return } }
            (shared.tell)();
        });
        self.say(effect);
        Ok(())
    }

    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> { self.say(effect); Ok(()) }

    fn DragLeave(&self) -> windows::core::Result<()> { self.0.state.lock().unwrap().over = false; (self.0.tell)(); Ok(()) }

    fn Drop(&self, _: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        self.say(effect);
        { let mut s = self.0.state.lock().unwrap(); (s.over, s.dropped) = (false, true); }
        (self.0.tell)();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;
    use std::time::{Duration, Instant};
    use windows::Win32::UI::WindowsAndMessaging::*;

    #[test]
    fn a_file_is_never_taken_away_from_its_place() {
        let all = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
        assert_eq!(answer(all, true), DROPEFFECT_COPY);
        assert_eq!(answer(DROPEFFECT_MOVE | DROPEFFECT_LINK, true), DROPEFFECT_LINK);
        assert_eq!(answer(DROPEFFECT_MOVE, true), DROPEFFECT_NONE);
        assert_eq!(answer(all, false), DROPEFFECT_NONE, "no files in it");
    }

    /// A program that takes its time before it says what is being dragged.
    #[implement(IDataObject, Agile = false)]
    struct Slow(AgileReference<IDataObject>, Duration);

    #[allow(non_snake_case)]
    impl IDataObject_Impl for Slow_Impl {
        fn GetData(&self, f: *const FORMATETC) -> windows::core::Result<STGMEDIUM> { std::thread::sleep(self.1); unsafe { self.0.resolve()?.GetData(f) } }
        fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> windows::core::Result<()> { Err(E_NOTIMPL.into()) }
        fn QueryGetData(&self, _: *const FORMATETC) -> HRESULT { S_OK }
        fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, _: *mut FORMATETC) -> HRESULT { E_NOTIMPL }
        fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> windows::core::Result<()> { Err(E_NOTIMPL.into()) }
        fn EnumFormatEtc(&self, _: u32) -> windows::core::Result<IEnumFORMATETC> { Err(E_NOTIMPL.into()) }
        fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> windows::core::Result<u32> { Err(OLE_E_ADVISENOTSUPPORTED.into()) }
        fn DUnadvise(&self, _: u32) -> windows::core::Result<()> { Err(OLE_E_ADVISENOTSUPPORTED.into()) }
        fn EnumDAdvise(&self) -> windows::core::Result<IEnumSTATDATA> { Err(OLE_E_ADVISENOTSUPPORTED.into()) }
    }

    /// Handles messages for so long. The longest time that took at once.
    fn pump(ms: u64) -> Duration {
        let (start, mut worst) = (Instant::now(), Duration::ZERO);
        while start.elapsed() < Duration::from_millis(ms) {
            unsafe {
                MsgWaitForMultipleObjects(None, false, 5, QS_ALLINPUT);
                let (busy, mut m) = (Instant::now(), MSG::default());
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { DispatchMessageW(&m); }
                worst = worst.max(busy.elapsed());
            }
        }
        worst
    }

    /// Everything Windows does in a drag, only without a mouse. The other program is a thread of its own, so every word
    /// between the two goes the same way as between two programs.
    #[test]
    fn our_thread_never_waits_for_a_slow_program() {
        let dir = std::env::temp_dir().join(format!("wincay-landing-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("one.txt");
        std::fs::write(&file, "text").unwrap();
        // Never shown.
        let h = unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), w!("Static"), None, WS_POPUP, 0, 0, 10, 10, None, None, None, None).unwrap() };
        let told = Arc::new(AtomicU32::new(0));
        let tell = told.clone();
        let landing = Landing::new(h, |all| all, move || { tell.fetch_add(1, Ordering::Relaxed); }).unwrap();
        for (slow, wait, drops, closed) in [(0, 300, true, false), (900, 1300, true, false), (900, 200, true, false), (0, 200, false, false), (0, 200, false, true)] {
            landing.close(closed);
            let target: IDropTarget = Target(landing.shared.clone()).into();
            let (target, from) = (AgileReference::new(&target).unwrap(), file.clone());
            let other = std::thread::spawn(move || unsafe {
                OleInitialize(None).unwrap();
                let data: IDataObject = Slow(AgileReference::new(&crate::carry::data(&[from]).unwrap()).unwrap(), Duration::from_millis(slow)).into();
                let (target, all) = (target.resolve().unwrap(), DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK);
                let mut effect = all;
                target.DragEnter(&data, MODIFIERKEYS_FLAGS(1), POINTL::default(), &mut effect).unwrap();
                pump(wait);
                effect = all;
                target.DragOver(MODIFIERKEYS_FLAGS(1), POINTL::default(), &mut effect).unwrap();
                if drops { effect = all; target.Drop(&data, MODIFIERKEYS_FLAGS(0), POINTL::default(), &mut effect).unwrap(); } else { target.DragLeave().unwrap(); }
                // It still has to answer whoever asks for the file.
                pump(slow + 200);
                effect
            });
            let mut worst = Duration::ZERO;
            // Letting go of our window's side is a call to this thread as well, so it has to go on handling messages.
            let mut heard = vec![];
            while !other.is_finished() { worst = worst.max(pump(20)); heard.push(landing.drag()); }
            let effect = other.join().unwrap();
            assert!(worst < Duration::from_millis(100), "our thread stood still for {worst:?}, the other program took {slow} ms");
            assert_eq!(heard.contains(&Drag::Over(1)), wait > slow && !closed, "slow {slow}, closed {closed}");
            assert_eq!(heard.iter().filter(|h| **h == Drag::Dropped(vec![file.clone()])).count(), drops as usize, "a drop is told once");
            assert_eq!(landing.drag(), Drag::None);
            assert_eq!(effect, if closed { DROPEFFECT_NONE } else { DROPEFFECT_COPY });
            assert!(file.exists() && told.swap(0, Ordering::Relaxed) > 0);
            println!("the other program took {slow} ms, our thread at most {worst:?}");
        }
        drop(landing);
        unsafe { DestroyWindow(h).unwrap(); }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
