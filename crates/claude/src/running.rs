//! Sessions that nobody has told us about: opened before Claude Code was connected, or without a connection at all.
//! Claude Code writes a small file for each running session. That is not documented, so it is only used to list them
//! and to find their windows, never for what they are doing.
use crate::connect::folder;
use serde_json::Value;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::*;
use windows::core::PWSTR;

#[derive(Clone, Debug, PartialEq)]
pub struct Running { pub pid: u32, pub name: String }

pub fn all() -> Vec<Running> {
    let Some(files) = folder().and_then(|f| std::fs::read_dir(f.join("sessions")).ok()) else { return vec![] };
    // Only .json. The .key files beside them are secrets.
    let texts = files.flatten().filter(|f| f.path().extension().is_some_and(|e| e == "json")).filter_map(|f| std::fs::read_to_string(f.path()).ok());
    let mut all: Vec<_> = texts.filter_map(|t| read(&t)).filter(|r| alive(r.pid)).collect();
    all.sort_by_key(|r| r.pid);
    all
}

/// Sessions without a person in front of them are left out. `claude -p` calls itself interactive as well, also when
/// we ask for the plan usage with it; only its entry point tells.
fn read(text: &str) -> Option<Running> {
    let v: Value = serde_json::from_str(text).ok()?;
    if v["kind"] != "interactive" || v["entrypoint"] == "sdk-cli" { return None }
    let name = v["name"].as_str().or_else(|| v["cwd"].as_str()?.rsplit(['\\', '/']).find(|p| !p.is_empty())).unwrap_or("Claude Code");
    Some(Running { pid: u32::try_from(v["pid"].as_u64()?).ok()?, name: name.into() })
}

/// The file stays behind when a session crashes, and Windows gives its number to another program later.
fn alive(pid: u32) -> bool {
    let (mut path, mut n, mut code) = ([0u16; 1024], 1024u32, 0u32);
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        // 259: still running.
        let runs = GetExitCodeProcess(p, &mut code).is_ok() && code == 259 && QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        let path = String::from_utf16_lossy(&path[..if runs { n as usize } else { 0 }]).to_lowercase();
        // During an update the running file is renamed to claude.exe.old.
        path.rsplit('\\').next().is_some_and(|f| f.starts_with("claude.exe") || f == "node.exe")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_claude_code_writes() {
        let r = |t| read(t).map(|r| (r.pid, r.name));
        assert_eq!(r(r#"{"pid":7,"cwd":"C:\\code\\website","kind":"interactive","name":"Fix the login"}"#), Some((7, "Fix the login".into())));
        assert_eq!(r(r#"{"pid":7,"cwd":"C:\\code\\website\\","kind":"interactive"}"#), Some((7, "website".into())));
        // Recorded from Claude Code 2.1.358 while it was asked for the plan usage.
        let ours = r#"{"pid":7,"cwd":"C:\\Users\\me\\AppData\\Local\\Temp","kind":"interactive","entrypoint":"sdk-cli","name":"temp-a7"}"#;
        let theirs = ours.replace("sdk-cli", "cli");
        assert_eq!(r(&theirs), Some((7, "temp-a7".into())));
        for other in [ours, r#"{"pid":7,"cwd":"x","kind":"print"}"#, r#"{"kind":"interactive"}"#, "half a fi"] { assert_eq!(r(other), None, "{other}"); }
    }

    #[test]
    fn this_test_is_not_claude() { assert!(!alive(std::process::id())); }
}
