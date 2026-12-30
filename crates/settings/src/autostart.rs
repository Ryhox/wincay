//! Starting with Windows, through a task that begins the moment the user signs in. The programs in Windows' normal
//! list start one after the other, so a card in that list would come half a minute late. Needs no admin rights.
use journal::Result;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Registry::*;
use windows::Win32::System::TaskScheduler::*;
use windows::Win32::System::Variant::VARIANT;
use windows::core::*;

/// Every user of the PC has a task of their own.
fn name() -> BSTR { BSTR::from(format!("Wincay for {}", var("USERNAME"))) }

fn var(name: &str) -> String { std::env::var(name).unwrap_or_default() }

fn tasks() -> Result<ITaskFolder> {
    unsafe {
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        let none = VARIANT::default();
        service.Connect(&none, &none, &none, &none)?;
        Ok(service.GetFolder(&BSTR::from("\\"))?)
    }
}

/// Starts normally, as this user and without admin rights. Without the other settings Windows would start it with
/// low priority, not start it on battery, and end it after three days.
fn describe(program: &Path) -> BSTR {
    let plain = |s: String| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let (user, program) = (plain(format!("{}\\{}", var("USERDOMAIN"), var("USERNAME"))), plain(program.display().to_string()));
    BSTR::from(format!(r#"<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
<RegistrationInfo><Description>Shows the cards of Wincay when you sign in.</Description></RegistrationInfo>
<Triggers><LogonTrigger><UserId>{user}</UserId></LogonTrigger></Triggers>
<Principals><Principal id="Author"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>4</Priority></Settings>
<Actions Context="Author"><Exec><Command>{program}</Command></Exec></Actions>
</Task>"#))
}

fn add(name: &BSTR, program: &Path) -> Result<()> {
    let none = VARIANT::default();
    unsafe { Ok(tasks()?.RegisterTask(name, &describe(program), TASK_CREATE_OR_UPDATE.0, &none, &none, TASK_LOGON_INTERACTIVE_TOKEN, &none).map(|_| ())?) }
}

fn remove(name: &BSTR) -> Result<()> {
    match unsafe { tasks()?.DeleteTask(name, 0) } { Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() => Ok(()), other => Ok(other?) }
}

fn is_there(name: &BSTR) -> bool { tasks().and_then(|t| unsafe { Ok(t.GetTask(name)?.Enabled()?) }).is_ok_and(|on| on.as_bool()) }

pub fn on() -> bool { is_there(&name()) }

/// The program the task starts.
pub fn program() -> Option<PathBuf> {
    unsafe {
        let action: IExecAction = tasks().ok()?.GetTask(&name()).ok()?.Definition().ok()?.Actions().ok()?.get_Item(1).ok()?.cast().ok()?;
        let mut path = BSTR::new();
        action.Path(&mut path).ok()?;
        Some(PathBuf::from(String::from_utf16_lossy(&path).trim_matches('"')))
    }
}

pub fn set(on: bool, program: &Path) -> Result<()> {
    if on { add(&name(), program)?; } else { remove(&name())?; }
    leave_list();
    Ok(())
}

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// Where Windows notes that the user switched a program off.
const APPROVED: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const ENTRY: PCWSTR = w!("Wincay");

/// Versions before the task used the normal list. Whoever is still in it gets the task instead.
pub fn renew() { if let Some(program) = listed() { let _ = set(true, &program); } }

/// The program in the normal list, if it is there and switched on.
fn listed() -> Option<PathBuf> {
    let (mut line, mut n, mut state, mut m) = ([0u16; 1024], 2048u32, [0u8; 12], 12u32);
    unsafe {
        if RegGetValueW(HKEY_CURRENT_USER, RUN, ENTRY, RRF_RT_REG_SZ, None, Some(line.as_mut_ptr().cast()), Some(&mut n)) != ERROR_SUCCESS { return None }
        let known = RegGetValueW(HKEY_CURRENT_USER, APPROVED, ENTRY, RRF_RT_REG_BINARY, None, Some(state.as_mut_ptr().cast()), Some(&mut m)) == ERROR_SUCCESS;
        // An odd first byte means switched off, in the Task Manager or in Windows' settings.
        if known && state[0] & 1 == 1 { return None }
    }
    Some(PathBuf::from(String::from_utf16_lossy(&line[..(n as usize / 2).saturating_sub(1)]).trim_matches('"')))
}

fn leave_list() { unsafe { for list in [RUN, APPROVED] { let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, list, ENTRY); } } }

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

    #[test]
    fn a_path_with_special_characters_stays_valid() {
        let text = String::from_utf16_lossy(&describe(Path::new(r"C:\Tom & Jerry\wincay.exe")));
        assert!(text.contains(r"<Command>C:\Tom &amp; Jerry\wincay.exe</Command>"));
    }

    /// Not at sign-in, because the task is gone again after a moment.
    #[test]
    #[ignore = "makes a real task for a moment"]
    fn a_real_task_comes_and_goes() {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).unwrap(); }
        let name = BSTR::from("Wincay test & more");
        assert!(!is_there(&name) && remove(&name).is_ok());
        add(&name, Path::new(r"C:\Tom & Jerry\wincay.exe")).unwrap();
        add(&name, Path::new(r"C:\Windows\System32\where.exe")).unwrap();
        let began = std::time::Instant::now();
        assert!(is_there(&name));
        println!("asking takes {:?}", began.elapsed());
        println!("{}", String::from_utf16_lossy(&unsafe { tasks().unwrap().GetTask(&name).unwrap().Xml().unwrap() }));
        remove(&name).unwrap();
        assert!(!is_there(&name));
    }
}
