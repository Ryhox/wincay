//! Files on their way from a card to wherever the user drops them. Windows' own drag and drop only comes back after the drop,
//! and a program they are held over may hang. So it runs on a thread of its own that has nothing to do with the input of
//! our windows (see guard.rs): the window keeps the mouse and tells this thread what it does.
use journal::Result;
use kit::downloads::Landed;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::System::Threading::GetThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// What would happen to the files if the user let go of them now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Over {
    /// Somebody would take it.
    pub takes: bool,
    /// It would not stay where it is.
    pub moves: bool,
    /// The name of the place, if the program there says one.
    pub place: Option<String>,
}

/// Some programs, like Windows' own terminal, only ask for the files after the drop is over. So long they still get an answer.
const LATE: Duration = Duration::from_secs(10);

const HOLD: u8 = 0;
const DROP: u8 = 1;
const CANCEL: u8 = 2;

#[derive(Default)]
struct State { order: AtomicU8, over: Mutex<Over>, end: Mutex<Option<Vec<Landed>>> }

pub struct Carry { state: Arc<State>, begin: Sender<()>, thread: u32 }

impl Carry {
    /// Gets everything ready. `tell` is called on another thread whenever `over` or `end` has something new.
    pub fn new(files: Vec<PathBuf>, tell: impl Fn() + Send + Sync + Clone + 'static) -> Self {
        let (state, (begin, begins)) = (Arc::<State>::default(), channel());
        let mine = state.clone();
        let thread = std::thread::spawn(move || {
            unsafe {
                if OleInitialize(None).is_err() { return }
                let (end, dropped) = carry(&files, &mine, &begins, tell.clone()).unwrap_or((Some(vec![Landed::Back; files.len()]), None));
                if end.is_some() { *mine.end.lock().unwrap() = end; tell(); }
                if let Some(data) = dropped { answer(data, LATE); }
                OleUninitialize();
            }
        });
        Self { state, begin, thread: unsafe { GetThreadId(HANDLE(thread.as_raw_handle())) } }
    }

    /// From now on other programs notice it. Without that there will be no end either.
    pub fn begin(&self) { let _ = self.begin.send(()); }
    /// The mouse is here on the screen now.
    pub fn moved(&self, at: POINT) { self.wake(WM_MOUSEMOVE, at); }
    /// The test program never drops anything, because it cannot know what is below the mouse.
    pub fn drop_it(&self, at: POINT) { self.order(if cfg!(feature = "probe") { CANCEL } else { DROP }, at); }
    pub fn cancel(&self) { self.order(CANCEL, POINT::default()); }

    fn order(&self, o: u8, at: POINT) {
        // Only the first one counts.
        let _ = self.state.order.compare_exchange(HOLD, o, Ordering::Relaxed, Ordering::Relaxed);
        self.wake(WM_LBUTTONUP, at);
    }

    /// Windows' drag looks at everything again when there is a message, at the place the message names and nowhere else. If the
    /// message belongs to no window, that is a place on the screen.
    fn wake(&self, m: u32, at: POINT) {
        let place = at.x as u16 as u32 | (at.y as u16 as u32) << 16;
        unsafe { let _ = PostThreadMessageW(self.thread, m, WPARAM(0), LPARAM(place as i32 as isize)); }
    }

    pub fn over(&self) -> Over { self.state.over.lock().unwrap().clone() }
    /// What has become of each of them.
    pub fn end(&self) -> Option<Vec<Landed>> { self.state.end.lock().unwrap().take() }
}

/// What has become of the files, or None if it never began. And what somebody has taken and may still want to read.
fn carry(files: &[PathBuf], state: &Arc<State>, begins: &Receiver<()>, tell: impl Fn() + Send + Sync + 'static) -> Result<(Option<Vec<Landed>>, Option<IDataObject>)> {
    let (data, ids) = (data(files)?, files.iter().map(|f| Identity::of(f)).collect::<Vec<_>>());
    if begins.recv().is_err() { return Ok((None, None)) }
    let source: IDropSource = Source { state: state.clone(), data: AgileReference::new(&data)?, tell: Box::new(tell) }.into();
    let mut effect = DROPEFFECT_NONE;
    unsafe {
        press_keys();
        let done = DoDragDrop(&data, &source, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK, &mut effect);
        // Large files take their time, and the folder they go to asks us for them meanwhile.
        if let Ok(a) = data.cast::<IDataObjectAsyncCapability>() { while a.InOperation().is_ok_and(|b| b.as_bool()) { pump(100); } }
        if done != DRAGDROP_S_DROP { return Ok((Some(vec![Landed::Back; files.len()]), None)) }
    }
    Ok((Some(files.iter().zip(ids).map(|(f, id)| landed(f, id, effect)).collect()), Some(data)))
}

/// Other programs reach the files through this thread, so it has to stay for as long as they may ask.
fn answer(data: IDataObject, long: Duration) {
    let end = Instant::now() + long;
    while let left = end.saturating_duration_since(Instant::now()) && !left.is_zero() { pump(left.as_millis() as u32 + 1); }
    drop(data);
}

/// What has become of the file.
fn landed(file: &Path, id: Option<Identity>, effect: DROPEFFECT) -> Landed {
    match id.and_then(|i| i.find()) {
        Some(now) if now != file => Landed::At(now),
        // Whoever reads it leaves it where it is, whatever they say. We never delete anything.
        _ if file.exists() => if effect == DROPEFFECT_NONE { Landed::Back } else { Landed::At(file.into()) },
        _ => Landed::Away,
    }
}

/// The files as Windows' own programs pass them on, so everybody understands them. A folder takes the files themselves, not
/// copies. What is not there any more is left out.
pub fn data(files: &[PathBuf]) -> Result<IDataObject> {
    unsafe {
        let all: Vec<IShellItem> = files.iter().filter_map(|f| SHCreateItemFromParsingName(&HSTRING::from(f.as_path()), None).ok()).collect();
        let data: IDataObject = if let [one] = &all[..] { one.BindToHandler(None, &BHID_DataObject)? } else {
            let ids: Vec<_> = all.iter().filter_map(|i| SHGetIDListFromObject(i).ok()).map(|i| i.cast_const()).collect();
            let list = SHCreateShellItemArrayFromIDLists(&ids);
            for i in ids { CoTaskMemFree(Some(i.cast())); }
            list?.BindToHandler(None, &BHID_DataObject)?
        };
        let memory = GlobalAlloc(GMEM_MOVEABLE, size_of::<u32>())?;
        *GlobalLock(memory).cast::<u32>() = DROPEFFECT_MOVE.0;
        let _ = GlobalUnlock(memory);
        let medium = STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: memory }, ..Default::default() };
        // From here on the data object owns the memory.
        data.SetData(&format(CFSTR_PREFERREDDROPEFFECT), &medium, true)?;
        // The folder may work in the background, so its window does not stand still meanwhile.
        if let Ok(a) = data.cast::<IDataObjectAsyncCapability>() { let _ = a.SetAsyncMode(true); }
        Ok(data)
    }
}

fn format(name: PCWSTR) -> FORMATETC { FORMATETC { cfFormat: unsafe { RegisterClipboardFormatW(name) } as u16, dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32, ..Default::default() } }

/// "Desktop", if the program under the mouse says what the place is called.
fn place(data: &IDataObject) -> Option<String> {
    unsafe {
        let mut medium = data.GetData(&format(CFSTR_DROPDESCRIPTION)).ok()?;
        let said = GlobalLock(medium.u.hGlobal).cast::<DROPDESCRIPTION>();
        let name = if said.is_null() { None } else { let s = (*said).szInsert; Some(String::from_utf16_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())])) };
        let _ = GlobalUnlock(medium.u.hGlobal);
        ReleaseStgMedium(&mut medium);
        name.filter(|n| !n.is_empty())
    }
}

// Not agile: Windows only calls it on the thread it was made on.
#[implement(IDropSource, Agile = false)]
struct Source { state: Arc<State>, data: AgileReference<IDataObject>, tell: Box<dyn Fn() + Send + Sync> }

impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, _: BOOL, _: MODIFIERKEYS_FLAGS) -> HRESULT {
        press_keys();
        match self.state.order.load(Ordering::Relaxed) { DROP => DRAGDROP_S_DROP, CANCEL => DRAGDROP_S_CANCEL, _ => S_OK }
    }

    /// Windows asks which cursor to show. We show it ourselves, and what would happen as well.
    fn GiveFeedback(&self, effect: DROPEFFECT) -> HRESULT {
        let new = if effect.0 & 7 == 0 { Over::default() } else { Over { takes: true, moves: effect.contains(DROPEFFECT_MOVE), place: self.data.resolve().ok().and_then(|d| place(&d)) } };
        if std::mem::replace(&mut *self.state.over.lock().unwrap(), new.clone()) != new { (self.tell)(); }
        S_OK
    }
}

/// This thread never saw the mouse go down, and the keyboard belongs to another program. Whoever the file is held over has to
/// know both: with Ctrl a folder copies.
pub fn press_keys() {
    let mut all = [0u8; 256];
    all[VK_LBUTTON.0 as usize] = 0x80;
    for k in [VK_CONTROL, VK_SHIFT, VK_MENU] { if unsafe { GetAsyncKeyState(k.0 as i32) } < 0 { all[k.0 as usize] = 0x80; } }
    unsafe { let _ = SetKeyboardState(&all); }
}

/// Handles messages for at most so many milliseconds.
fn pump(ms: u32) {
    unsafe {
        MsgWaitForMultipleObjects(None, false, ms, QS_ALLINPUT);
        let mut m = MSG::default();
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { DispatchMessageW(&m); }
    }
}

/// The number a drive gives a file. It keeps it under another name and in another folder.
struct Identity { folder: std::fs::File, id: FILE_ID_INFO }

/// For looking only. Nobody else is kept from anything.
fn look(p: &Path) -> std::io::Result<std::fs::File> { std::fs::OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES.0).share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0).custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0).open(p) }

impl Identity {
    fn of(file: &Path) -> Option<Self> {
        let (folder, f, mut id) = (look(file.parent()?).ok()?, look(file).ok()?, FILE_ID_INFO::default());
        unsafe { GetFileInformationByHandleEx(HANDLE(f.as_raw_handle()), FileIdInfo, (&raw mut id).cast(), size_of::<FILE_ID_INFO>() as u32).ok()?; }
        Some(Self { folder, id })
    }

    /// Where the file is now, if it is still on the same drive.
    fn find(&self) -> Option<PathBuf> {
        let id = FILE_ID_DESCRIPTOR { dwSize: size_of::<FILE_ID_DESCRIPTOR>() as u32, Type: ExtendedFileIdType, Anonymous: FILE_ID_DESCRIPTOR_0 { ExtendedFileId: self.id.FileId } };
        unsafe {
            let f = kit::programs::Handle(OpenFileById(HANDLE(self.folder.as_raw_handle()), &id, FILE_READ_ATTRIBUTES.0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, None, FILE_FLAG_BACKUP_SEMANTICS).ok()?);
            let mut name = [0u16; 1024];
            let n = GetFinalPathNameByHandleW(f.0, &mut name, FILE_NAME_NORMALIZED) as usize;
            let path = String::from_utf16(name.get(..n).filter(|n| !n.is_empty())?).ok()?;
            Some(PathBuf::from(match path.strip_prefix(r"\\?\UNC\") { Some(p) => format!(r"\\{p}"), None => path.strip_prefix(r"\\?\").unwrap_or(&path).into() }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Drops a file on a real folder, the same way Windows does it, only without a mouse.
    fn drop_on(folder: &Path, data: &IDataObject, keys: MODIFIERKEYS_FLAGS) -> (DROPEFFECT, Option<String>) {
        unsafe {
            let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(folder), None).unwrap();
            let target: IDropTarget = item.BindToHandler(None, &BHID_SFUIObject).unwrap();
            let all = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
            let mut effect = all;
            target.DragEnter(data, keys, POINTL::default(), &mut effect).unwrap();
            effect = all;
            target.DragOver(keys, POINTL::default(), &mut effect).unwrap();
            let (seen, name) = (effect, place(data));
            effect = all;
            target.Drop(data, keys, POINTL::default(), &mut effect).unwrap();
            if let Ok(a) = data.cast::<IDataObjectAsyncCapability>() { for _ in 0..50 { if !a.InOperation().unwrap().as_bool() { break } pump(100); } }
            (seen, name)
        }
    }

    /// Notes what is held over its window, and takes it.
    #[implement(IDropTarget)]
    struct Taker(Arc<Mutex<Vec<&'static str>>>);
    impl IDropTarget_Impl for Taker_Impl {
        fn DragEnter(&self, _: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, e: *mut DROPEFFECT) -> windows::core::Result<()> { self.0.lock().unwrap().push("enter"); unsafe { *e = DROPEFFECT_COPY; } Ok(()) }
        fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, e: *mut DROPEFFECT) -> windows::core::Result<()> { unsafe { *e = DROPEFFECT_COPY; } Ok(()) }
        fn DragLeave(&self) -> windows::core::Result<()> { self.0.lock().unwrap().push("leave"); Ok(()) }
        fn Drop(&self, _: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, e: *mut DROPEFFECT) -> windows::core::Result<()> { self.0.lock().unwrap().push("drop"); unsafe { *e = DROPEFFECT_COPY; } Ok(()) }
    }

    /// Without it the mouse goes through this kind of window.
    const SS_NOTIFY: u32 = 0x100;

    /// With Windows' real drag, over windows that lie beside all monitors, so nobody sees them and no mouse is needed.
    #[test]
    fn a_file_lands_where_it_is_held() {
        let file = std::env::temp_dir().join(format!("wincay held {}.txt", std::process::id()));
        std::fs::write(&file, "text").unwrap();
        unsafe {
            OleInitialize(None).unwrap();
            let window = |x: i32, y: i32| {
                let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("Static"), None, WS_POPUP | WS_VISIBLE | WINDOW_STYLE(SS_NOTIFY), x, y, 40, 40, None, None, None, None).unwrap();
                let seen = Arc::new(Mutex::new(vec![]));
                RegisterDragDrop(hwnd, &IDropTarget::from(Taker(seen.clone()))).unwrap();
                (hwnd, seen, POINT { x: x + 20, y: y + 20 })
            };
            let all = [window(-20_000, -15_000), window(20_000, -15_000), window(-20_000, 15_000)];
            let carry = Carry::new(vec![file.clone()], || {});
            carry.begin();
            let mut takes = vec![];
            for (.., at) in &all { for _ in 0..12 { carry.moved(*at); pump(10); } takes.push(carry.over().takes); }
            // Otherwise it would land wherever Windows looks instead.
            assert_eq!(*all[2].1.lock().unwrap(), ["enter"]);
            carry.drop_it(all[2].2);
            let mut end = None;
            for _ in 0..100 { end = carry.end(); if end.is_some() { break } pump(10); }
            let seen: Vec<_> = all.iter().map(|w| w.1.lock().unwrap().clone()).collect();
            for (hwnd, ..) in all { RevokeDragDrop(hwnd).unwrap(); DestroyWindow(hwnd).unwrap(); }
            assert_eq!(takes, [true; 3]);
            assert_eq!(seen, [vec!["enter", "leave"], vec!["enter", "leave"], vec!["enter", "drop"]]);
            assert_eq!(end, Some(vec![Landed::At(file.clone())]));
        }
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn whoever_asks_after_the_drop_still_gets_the_file() {
        let file = std::env::temp_dir().join(format!("wincay late {}.txt", std::process::id()));
        std::fs::write(&file, "text").unwrap();
        let (give, take) = channel();
        let (path, card) = (file.clone(), std::thread::spawn({ let file = file.clone(); move || unsafe {
            OleInitialize(None).unwrap();
            let data = data(&[file]).unwrap();
            give.send(AgileReference::new(&data).unwrap()).unwrap();
            answer(data, Duration::from_millis(900));
            OleUninitialize();
        } }));
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).unwrap();
            let data = take.recv().unwrap();
            std::thread::sleep(Duration::from_millis(300));
            let read = || -> windows::core::Result<PathBuf> {
                let mut medium = data.resolve()?.GetData(&FORMATETC { cfFormat: CF_HDROP.0, ..format(CFSTR_PREFERREDDROPEFFECT) })?;
                let mut name = [0u16; 1024];
                let n = DragQueryFileW(HDROP(medium.u.hGlobal.0), 0, Some(&mut name)) as usize;
                ReleaseStgMedium(&mut medium);
                Ok(PathBuf::from(String::from_utf16_lossy(&name[..n])))
            };
            assert_eq!(read().unwrap(), path);
            card.join().unwrap();
            assert!(read().is_err(), "without that thread nobody answers");
            CoUninitialize();
        }
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn a_folder_takes_the_file_itself_and_we_know_where_it_is() {
        use windows::Win32::System::SystemServices::{MK_CONTROL, MK_LBUTTON};
        unsafe { OleInitialize(None).unwrap(); }
        let dir = std::fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("wincay-carry-{}", std::process::id()));
        let dir = PathBuf::from(dir.to_string_lossy().trim_start_matches(r"\\?\"));
        let (from, to) = (dir.join("from"), dir.join("to"));
        for d in [&from, &to] { std::fs::create_dir_all(d).unwrap(); }
        let make = |name: &str| { let p = from.join(name); std::fs::write(&p, "text").unwrap(); let id = Identity::of(&p); (p, id) };

        let (file, id) = make("one.txt");
        let (effect, name) = drop_on(&to, &data(std::slice::from_ref(&file)).unwrap(), MK_LBUTTON);
        assert_eq!((effect, name.as_deref()), (DROPEFFECT_MOVE, Some("to")));
        assert_eq!(landed(&file, id, DROPEFFECT_NONE), Landed::At(to.join("one.txt")));
        assert!(!file.exists());

        let (file, id) = make("two.txt");
        let (effect, _) = drop_on(&to, &data(std::slice::from_ref(&file)).unwrap(), MK_LBUTTON | MK_CONTROL);
        assert_eq!((effect, landed(&file, id, effect)), (DROPEFFECT_COPY, Landed::At(file.clone())), "with Ctrl it copies");
        assert!(to.join("two.txt").exists() && file.exists());

        // Several from different folders, and one that somebody has deleted meanwhile.
        let other = dir.join("other");
        std::fs::create_dir_all(other.join("folder")).unwrap();
        std::fs::write(other.join("five.txt"), "text").unwrap();
        let (file, _) = make("four.txt");
        let all = [file, other.join("five.txt"), other.join("folder"), from.join("gone.txt")];
        let ids: Vec<_> = all.iter().map(|f| Identity::of(f)).collect();
        let (effect, _) = drop_on(&to, &data(&all).unwrap(), MK_LBUTTON);
        assert_eq!(effect, DROPEFFECT_MOVE);
        assert_eq!(all.iter().zip(ids).map(|(f, id)| landed(f, id, DROPEFFECT_NONE)).collect::<Vec<_>>(),
            [Landed::At(to.join("four.txt")), Landed::At(to.join("five.txt")), Landed::At(to.join("folder")), Landed::Away]);
        assert!(data(&[from.join("gone.txt")]).is_err(), "nothing is left to carry");

        let (file, id) = make("three.txt");
        assert_eq!(landed(&file, id, DROPEFFECT_NONE), Landed::Back, "nobody wanted it");
        let id = Identity::of(&file);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(landed(&file, id, DROPEFFECT_MOVE), Landed::Away);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
