//! Which program writes a file, and how much. The file is asked and not the program, so no other program is opened for
//! more than its name and its counters, which is also all the Task Manager sees.
use crate::folder::open;
use kit::icon;
use kit::loads::{Home, Seen};
use kit::programs::{self, Handle};
use kit::song::Picture;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use windows::Wdk::Storage::FileSystem::{FileProcessIdsUsingFileInformation, NtQueryInformationFile};
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::{DeviceIoControl, IO_STATUS_BLOCK};
use windows::Win32::System::Ioctl::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Services::*;
use windows::Win32::System::Threading::*;

/// A program that is downloading.
pub struct Program {
    pub name: String,
    pub icon: Option<Arc<Picture>>,
    /// None: a service of Windows, which has no window anybody could go to.
    pub home: Option<Home>,
    pid: u32,
    /// None: Windows does not let us count what its own services write.
    process: Option<Handle>,
    wrote: u64,
}

/// A process that writes a file, before anybody has asked for its name and its icon.
pub struct Writer { pid: u32, pub exe: PathBuf }

impl Writer {
    fn new(pid: u32) -> Option<Self> { Some(Self { pid, exe: programs::file(&programs::open(pid)?)? }) }
    pub fn program(&self) -> Program { Program::new(self.pid).unwrap_or_else(|| Program::service(self.pid)) }
}

impl Program {
    fn new(pid: u32) -> Option<Self> {
        let process = programs::open(pid)?;
        let exe = programs::file(&process)?;
        let name = programs::says(&exe, "FileDescription").unwrap_or_else(|| exe.file_stem().unwrap_or_default().to_string_lossy().into_owned());
        let [icon, _] = icon::of(&exe, 0);
        let mut p = Self { name, icon, home: Some(Home { pid, exe }), pid, process: Some(process), wrote: 0 };
        p.wrote();
        Some(p)
    }

    /// A service, for example the one that loads updates. Windows knows what it is called, in the language of the user.
    fn service(pid: u32) -> Self { Self { name: service(pid).unwrap_or_else(|| "Windows".into()), icon: None, home: None, pid, process: None, wrote: 0 } }

    /// Whether it still has this file open.
    pub fn has(&self, file: &Path) -> bool { users(file).contains(&self.pid) }

    pub fn is_there(&self) -> bool { self.process.as_ref().is_none_or(|p| unsafe { WaitForSingleObject(p.0, 0) } == WAIT_TIMEOUT) }

    /// Bytes since the last time. None: nobody knows.
    pub fn wrote(&mut self) -> Option<u64> {
        let now = written(self.process.as_ref()?)?;
        Some(now.saturating_sub(std::mem::replace(&mut self.wrote, now)))
    }
}

/// Bytes a process has written since it was started.
fn written(process: &Handle) -> Option<u64> {
    let mut c = IO_COUNTERS::default();
    unsafe { GetProcessIoCounters(process.0, &mut c) }.ok()?;
    Some(c.WriteTransferCount)
}

/// The program that has not finished this file yet. Anybody else has it open for a moment at most, so ask again if
/// this one has let it go.
pub fn holder(file: &Path) -> Option<Writer> { users(file).into_iter().filter(|p| is_program(*p)).find_map(Writer::new) }

/// A program the user has started. Virus scanners, the search and others that look into every new file are services and
/// run in a session of their own. The desktop does not download anything either, and neither do we.
fn is_program(pid: u32) -> bool {
    let session = |pid: u32| { let mut s = 0; unsafe { ProcessIdToSessionId(pid, &mut s) }.ok().map(|_| s) };
    pid != std::process::id() && session(pid).is_some_and(|s| Some(s) == session(std::process::id())) && programs::shell() != Some(pid)
}

/// What the service manager calls the service in this process.
fn service(pid: u32) -> Option<String> {
    unsafe {
        let all = OpenSCManagerW(None, None, SC_MANAGER_ENUMERATE_SERVICE).ok()?;
        // Eight bytes each, so that the table lies on a boundary Windows accepts.
        let (mut table, mut need, mut n) = (vec![0u64; 32 << 10], 0, 0);
        let bytes = std::slice::from_raw_parts_mut(table.as_mut_ptr().cast::<u8>(), size_of_val(&*table));
        // One that does not fit is missing, and then the name is only a general one.
        let _ = EnumServicesStatusExW(all, SC_ENUM_PROCESS_INFO, SERVICE_WIN32, SERVICE_ACTIVE, Some(bytes), &mut need, &mut n, None, None);
        let _ = CloseServiceHandle(all);
        let rows = std::slice::from_raw_parts(table.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(), n as usize);
        rows.iter().find(|s| s.ServiceStatusProcess.dwProcessId == pid).and_then(|s| s.lpDisplayName.to_string().ok())
    }
}

/// How a file is right now. Programs often reserve its full size first, and then Windows knows how far it has been
/// filled. Asking needs no rights, whoever has it open. None: there is no such file.
pub fn seen(file: &Path) -> Option<Seen> {
    let h = open(file, 0, FILE_FLAG_BACKUP_SEMANTICS).ok()?;
    let mut i = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(h.0, &mut i) }.ok()?;
    let both = |high: u32, low: u32| (high as u64) << 32 | low as u64;
    let size = both(i.nFileSizeHigh, i.nFileSizeLow);
    let is_file = i.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 == 0;
    is_file.then(|| Seen { size, changed: both(i.ftLastWriteTime.dwHighDateTime, i.ftLastWriteTime.dwLowDateTime), filled: filled(&h).unwrap_or(size) })
}

/// None: this drive does not say it.
fn filled(h: &Handle) -> Option<u64> {
    let ask = FILE_REGION_INPUT { FileOffset: 0, Length: i64::MAX, DesiredUsage: FILE_REGION_USAGE_VALID_CACHED_DATA };
    // A head of 16 bytes and then the regions, of 24 bytes each. The rest of the file comes last.
    let (mut all, mut n) = ([0u64; 2 + 3 * 8], 0);
    unsafe { DeviceIoControl(h.0, FSCTL_QUERY_FILE_REGIONS, Some((&raw const ask).cast()), size_of_val(&ask) as u32, Some(all.as_mut_ptr().cast()), size_of_val(&all) as u32, Some(&mut n), None) }.ok()?;
    let count = (all[1] as u32 as usize).min(8);
    Some(all[2..].as_chunks::<3>().0[..count].iter().filter(|r| r[2] as u32 & FILE_REGION_USAGE_VALID_CACHED_DATA != 0).map(|r| r[1]).sum())
}

/// Everybody else who has this file open. Windows needs some 10 ms to find out.
pub fn users(file: &Path) -> Vec<u32> {
    let Ok(h) = open(file, FILE_READ_ATTRIBUTES.0, FILE_FLAG_BACKUP_SEMANTICS) else { return vec![] };
    // A number, and then as many processes.
    let (mut all, mut io) = ([0usize; 64], IO_STATUS_BLOCK::default());
    let done = unsafe { NtQueryInformationFile(h.0, &mut io, all.as_mut_ptr().cast(), size_of_val(&all) as u32, FileProcessIdsUsingFileInformation) };
    if done.is_err() { return vec![] }
    let n = (all[0] as u32 as usize).min(all.len() - 1);
    all[1..=n].iter().map(|p| *p as u32).filter(|p| *p != std::process::id()).collect()
}

/// Who has a connection to somewhere else, and how much each of them writes.
#[derive(Default)]
pub struct Online { names: HashMap<u32, String>, connected: Vec<u32>, online: Vec<String>, counts: HashMap<u32, (Handle, u64)>, most: Option<(u32, u64)> }

impl Online {
    /// Looks at everything again. Browsers and others split their work, so one process of a program may load and another
    /// one may write.
    pub fn read(&mut self) {
        self.names = programs::running().into_iter().map(|p| (p.pid, p.name)).collect();
        self.connected = connected();
        let mut all: Vec<String> = self.connected.iter().filter_map(|p| self.names.get(p).cloned()).collect();
        all.sort();
        all.dedup();
        self.online = all;
        let mine: Vec<u32> = self.names.iter().filter(|(p, n)| self.online.contains(n) && is_program(**p)).map(|n| *n.0).collect();
        self.counts.retain(|p, _| mine.contains(p));
        self.most = None;
        for p in mine {
            match self.counts.get_mut(&p) {
                Some((h, last)) => if let Some(n) = written(h) { let new = n.saturating_sub(std::mem::replace(last, n)); if self.most.is_none_or(|m| new > m.1) { self.most = Some((p, new)); } },
                None => if let Some(h) = programs::open(p) && let Some(n) = written(&h) { self.counts.insert(p, (h, n)); },
            }
        }
    }

    /// Forgets the programs, so that none of them is held while nothing arrives.
    pub fn rest(&mut self) { *self = Self::default(); }

    /// The program that has written the most since the last look, if these files can be what it wrote.
    pub fn most(&self, bytes: u64) -> Option<Writer> { self.most.filter(|m| is_from(bytes, m.1)).and_then(|m| Writer::new(m.0)) }

    /// Some leave the loading to a second program whose name begins like their own.
    fn loads(&self, name: &str) -> bool {
        let stem = |n: &str| n.rsplit_once('.').map_or(n, |n| n.0).to_lowercase();
        let mine = stem(name);
        self.online.iter().map(|n| stem(n)).any(|n| n == mine || mine.len() > 2 && n.starts_with(&mine))
    }

    /// The program of these that downloads. A service only if it has a connection itself, because virus scanners have
    /// every file open for a moment as well.
    pub fn writer(&self, users: &[u32]) -> Option<Writer> {
        let (own, others): (Vec<_>, Vec<_>) = users.iter().copied().partition(|p| is_program(*p));
        let program = own.into_iter().filter(|p| self.names.get(p).is_some_and(|n| self.loads(n))).find_map(Writer::new);
        program.or_else(|| others.into_iter().find(|p| self.connected.contains(p)).map(|pid| Writer { pid, exe: format!("service {pid}").into() }))
    }
}

/// Whether so many bytes in files can come from a program that wrote so many. One that wrote much more was busy with
/// something else, like a browser with its cache during a film, and the files are from somebody who is already gone.
fn is_from(files: u64, wrote: u64) -> bool { (files / 2..=files.saturating_mul(2)).contains(&wrote) }

/// Processes with an open connection to another computer.
fn connected() -> Vec<u32> {
    const OPEN: u32 = MIB_TCP_STATE_ESTAB.0 as u32;
    let mut all = vec![];
    for family in [AF_INET, AF_INET6] {
        // Eight bytes each, so that the table lies on a boundary Windows accepts.
        let (mut table, mut n) = (vec![0u64; 4096], 0);
        for _ in 0..3 {
            n = size_of_val(&*table) as u32;
            let e = unsafe { GetExtendedTcpTable(Some(table.as_mut_ptr().cast()), &mut n, false, family.0 as u32, TCP_TABLE_OWNER_PID_CONNECTIONS, 0) };
            if e != ERROR_INSUFFICIENT_BUFFER.0 { if e != 0 { n = 0; } break }
            table.resize(n as usize / 8 + 512, 0);
        }
        if n == 0 { continue }
        unsafe {
            if family == AF_INET {
                let t = &*table.as_ptr().cast::<MIB_TCPTABLE_OWNER_PID>();
                let rows = std::slice::from_raw_parts(t.table.as_ptr(), t.dwNumEntries as usize);
                all.extend(rows.iter().filter(|r| r.dwState == OPEN && r.dwRemoteAddr as u8 != 127).map(|r| r.dwOwningPid));
            } else {
                let t = &*table.as_ptr().cast::<MIB_TCP6TABLE_OWNER_PID>();
                let rows = std::slice::from_raw_parts(t.table.as_ptr(), t.dwNumEntries as usize);
                all.extend(rows.iter().filter(|r| r.dwState == OPEN && !std::net::Ipv6Addr::from(r.ucRemoteAddr).is_loopback()).map(|r| r.dwOwningPid));
            }
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_film_in_the_browser_is_not_the_one_who_wrote_the_files_of_others() {
        assert!(is_from(100, 100) && is_from(100, 60) && is_from(100, 190));
        assert!(!is_from(100, 10) && !is_from(100, 900));
    }

    #[test]
    fn knows_who_has_a_file_open() {
        let path = std::env::temp_dir().join(format!("wincay-writer-{}", std::process::id()));
        std::fs::write(&path, "text").unwrap();
        assert!(users(&path).is_empty());
        // Any other program that holds a file open for a moment.
        let mut other = std::process::Command::new("cmd").args(["/c", "pause"]).stdin(std::fs::File::open(&path).unwrap()).stdout(std::fs::File::create(&path).unwrap()).spawn().unwrap();
        let seen = (0..50).any(|_| { std::thread::sleep(std::time::Duration::from_millis(1)); users(&path).contains(&other.id()) });
        other.wait().unwrap();
        std::fs::remove_file(path).unwrap();
        assert!(seen);
        assert!(!is_program(std::process::id()) && !is_program(4) && programs::shell().is_none_or(|s| !is_program(s)));
        let me = Writer::new(std::process::id()).unwrap();
        assert_eq!(me.exe, std::env::current_exe().unwrap());
        assert!(me.program().is_there());
    }

    #[test]
    fn knows_how_much_of_a_file_is_only_reserved() {
        use std::io::Write;
        let path = std::env::temp_dir().join(format!("wincay-filled-{}", std::process::id()));
        let mut file = std::fs::File::create(&path).unwrap();
        file.set_len(32 << 20).unwrap();
        let filled = |p: &Path| seen(p).map(|s| s.filled);
        let empty = filled(&path);
        file.write_all(&vec![7; 5 << 20]).unwrap();
        let some = filled(&path);
        file.set_len(5 << 20).unwrap();
        let all = filled(&path);
        drop(file);
        std::fs::remove_file(path).unwrap();
        assert_eq!([empty, some, all], [Some(0), Some(5 << 20), Some(5 << 20)]);
    }

    #[test]
    fn a_service_has_the_name_windows_gives_it() {
        // The service manager itself starts all others, and one of those is running on every PC.
        let running = programs::running().into_iter().filter(|p| !is_program(p.pid)).find_map(|p| service(p.pid));
        assert!(running.is_some_and(|n| !n.is_empty()));
        assert_eq!(service(4), None);
    }

    #[test]
    fn a_program_may_load_with_the_help_of_another_one() {
        let o = Online { online: vec!["git-remote-https.exe".into(), "Shop.exe".into()], ..Online::default() };
        assert_eq!(["git.exe", "shop.exe", "cargo.exe", "g.exe"].map(|n| o.loads(n)), [true, true, false, false]);
    }
}
