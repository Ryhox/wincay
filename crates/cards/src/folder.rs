//! What happens in a folder, or in all folders of a drive. Windows collects it, so nothing is asked again and again.
use journal::Result;
use kit::arrivals::Event;
use kit::programs::Handle;
use std::path::Path;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::*;
use windows::Win32::System::Threading::CreateEventW;
use windows::core::*;

/// Opens a file, a folder or a drive. Others may still write, rename and delete it.
pub fn open(path: &Path, access: u32, flags: FILE_FLAGS_AND_ATTRIBUTES) -> Result<Handle> {
    unsafe { Ok(CreateFileW(&HSTRING::from(path), access, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, None, OPEN_EXISTING, flags, None).map(Handle)?) }
}

/// The mark for files from the internet lies in a stream of its own beside the file. Missing in the bindings.
const FILE_NOTIFY_CHANGE_STREAM_NAME: FILE_NOTIFY_CHANGE = FILE_NOTIFY_CHANGE(0x200);
const FILE_ACTION_ADDED_STREAM: FILE_ACTION = FILE_ACTION(6);
const MARK: &str = ":Zone.Identifier";

pub struct Watch {
    dir: Handle,
    /// Set when something has happened.
    pub ready: Handle,
    /// Windows writes to both for as long as a question is open, so they never move.
    io: Box<OVERLAPPED>,
    buffer: Box<[u32]>,
    deep: bool,
    asked: bool,
    /// So much has happened at once that Windows could not keep all of it.
    pub lost: bool,
}

impl Watch {
    /// `deep`: with everything below it, but only new, gone and renamed files, and the mark for those from the internet.
    /// Everything that is written there would be far too much.
    pub fn new(path: &Path, deep: bool) -> Result<Self> {
        let dir = open(path, FILE_LIST_DIRECTORY.0, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED)?;
        let mut w = Self { dir, ready: Handle(unsafe { CreateEventW(None, true, false, None)? }), io: Default::default(), buffer: vec![0; if deep { 65536 } else { 4096 }].into(), deep, asked: false, lost: false };
        w.ask()?;
        Ok(w)
    }

    fn ask(&mut self) -> Result<()> {
        *self.io = OVERLAPPED { hEvent: self.ready.0, ..Default::default() };
        let what = FILE_NOTIFY_CHANGE_FILE_NAME | if self.deep { FILE_NOTIFY_CHANGE_STREAM_NAME } else { FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SIZE };
        unsafe { ReadDirectoryChangesW(self.dir.0, self.buffer.as_mut_ptr().cast(), size_of_val(&*self.buffer) as u32, self.deep, what, None, Some(&mut *self.io), None)?; }
        self.asked = true;
        Ok(())
    }

    /// Everything since the last time. It fails when the folder is gone.
    pub fn read(&mut self) -> Result<Vec<Event>> {
        let mut n = 0;
        if let Err(e) = unsafe { GetOverlappedResult(self.dir.0, &*self.io, &mut n, false) } {
            if e.code() == ERROR_IO_INCOMPLETE.to_hresult() { return Ok(vec![]) }
            self.asked = false;
            return Err(e.into())
        }
        self.asked = false;
        self.lost = n == 0;
        let all = events(&self.buffer, n as usize);
        self.ask()?;
        Ok(all)
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        // The buffer belongs to Windows until it has really stopped.
        if self.asked { unsafe { let _ = CancelIoEx(self.dir.0, Some(&*self.io)); let _ = GetOverlappedResult(self.dir.0, &*self.io, &mut 0, true); } }
    }
}

/// Reads what Windows has written.
fn events(buffer: &[u32], n: usize) -> Vec<Event> {
    const HEAD: usize = 12;
    let bytes: Vec<u8> = buffer.iter().flat_map(|w| w.to_le_bytes()).take(n).collect();
    let word = |at: usize| bytes.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let (mut all, mut at, mut old) = (vec![], 0, None);
    while at + HEAD <= bytes.len() {
        let name = bytes.get(at + HEAD..at + HEAD + word(at + 8) as usize).unwrap_or_default();
        let name = String::from_utf16_lossy(&name.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect::<Vec<_>>());
        match FILE_ACTION(word(at + 4)) {
            FILE_ACTION_ADDED_STREAM => if let Some(n) = name.find(MARK) { all.push(Event::Marked(name[..n].into())); },
            _ if name.contains(MARK) => {}
            FILE_ACTION_ADDED => all.push(Event::Added(name)),
            FILE_ACTION_REMOVED => all.push(Event::Gone(name)),
            FILE_ACTION_RENAMED_OLD_NAME => old = Some(name),
            // Both halves of a new name always come together.
            FILE_ACTION_RENAMED_NEW_NAME => all.push(old.take().map_or(Event::Added(name.clone()), |o| Event::Renamed(o, name))),
            _ => all.push(Event::Changed(name)),
        }
        match word(at) { 0 => break, next => at += next as usize }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_windows_writes() {
        let entry = |action: u32, name: &str, last: bool| {
            let name: Vec<u8> = name.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
            let size = (12 + name.len()).next_multiple_of(4);
            let mut e: Vec<u8> = [if last { 0 } else { size as u32 }, action, name.len() as u32].iter().flat_map(|w| w.to_le_bytes()).collect();
            e.extend(name);
            e.resize(size, 0);
            e
        };
        let all = [entry(1, "a.part", false), entry(4, "a.part", false), entry(5, "Größe.pdf", false), entry(3, "Größe.pdf", true)].concat();
        let words: Vec<u32> = all.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect();
        assert_eq!(events(&words, all.len()), [Event::Added("a.part".into()), Event::Renamed("a.part".into(), "Größe.pdf".into()), Event::Changed("Größe.pdf".into())]);
        assert_eq!(events(&words, 0), []);
        let all = [entry(6, "b.zip:Zone.Identifier:$DATA", false), entry(6, "c.txt:other", true)].concat();
        let words: Vec<u32> = all.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect();
        assert_eq!(events(&words, all.len()), [Event::Marked("b.zip".into())]);
    }
}
