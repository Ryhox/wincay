//! The folder in which a new version waits beside our programs: `new` holds its files, `old` those it has replaced.
use crate::key;
use crate::list::{File, List};
use crate::version::Version;
use crate::{ALIVE, own};
use std::fs;
use std::io::Result;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use windows::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

/// Written last, so a version whose list is there is complete.
const LIST: &str = "update.txt";
/// The version that did not run here. It is not tried again by itself.
const REFUSED: &str = "refused.txt";
/// So long a program may take to say that it runs. A virus scanner may look at it first.
const ANSWER: Duration = Duration::from_secs(20);

pub struct Stage { dir: PathBuf }

impl Stage {
    pub fn new(home: &Path) -> Self { Self { dir: home.join("update") } }
    pub fn new_file(&self, name: &str) -> PathBuf { self.dir.join("new").join(name) }
    pub fn old_file(&self, name: &str) -> PathBuf { self.dir.join("old").join(name) }

    /// The version that waits here: newer than this one, signed by us, and every file is still what was signed.
    pub fn ready(&self) -> Option<List> {
        let list = List::read(&fs::read_to_string(self.new_file(LIST)).ok()?, &key::ours()?).filter(|l| l.version > own())?;
        list.files.iter().all(|f| fs::read(self.new_file(&f.name)).is_ok_and(|d| f.is(&d))).then_some(list)
    }

    pub fn fill(&self, list: &str, files: &[(&File, &[u8])]) -> Result<()> {
        self.clean();
        fs::create_dir_all(self.dir.join("new"))?;
        for (f, data) in files { fs::write(self.new_file(&f.name), data)?; }
        fs::write(self.new_file(LIST), list)
    }

    /// Tries every program of the new version. Windows or a virus scanner may stop it, and better here than later.
    pub fn runs(&self, list: &List) -> bool {
        // No message box if one of them does not start. They inherit that.
        unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX); }
        list.files.iter().filter(|f| f.name.ends_with(".exe")).all(|f| {
            let Ok(mut p) = Command::new(self.new_file(&f.name)).arg("alive").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).spawn() else { return false };
            let end = Instant::now() + ANSWER;
            loop {
                match p.try_wait() {
                    Ok(Some(s)) => return s.code() == Some(ALIVE),
                    Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(20)),
                    _ => { let _ = p.kill(); return false }
                }
            }
        })
    }

    pub fn refused(&self) -> Option<Version> { fs::read_to_string(self.dir.join(REFUSED)).ok()?.trim().parse().ok() }
    pub fn refuse(&self, v: Version) { let _ = fs::create_dir_all(&self.dir).and_then(|_| fs::write(self.dir.join(REFUSED), v.to_string())); }

    /// Takes away what is left of the last update. A program that is still running stays until the next time.
    pub fn clean(&self) {
        for d in ["new", "old"] {
            for f in fs::read_dir(self.dir.join(d)).into_iter().flatten().flatten() { let _ = fs::remove_file(f.path()); }
            let _ = fs::remove_dir(self.dir.join(d));
        }
        // Only if nothing is in it.
        let _ = fs::remove_dir(&self.dir);
    }
}
