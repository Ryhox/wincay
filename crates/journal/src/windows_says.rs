//! What Windows itself wrote down about crashes: of our programs, when they had no time left to do it themselves,
//! and of the two parts of Windows our cards live in. Any user may read that list.
use crate::entry::{Entry, Module, Part};
use crate::file::{CRASHED, ENDED, entries, is_problem, time};
use windows::Win32::Foundation::*;
use windows::Win32::System::EventLog::*;
use windows::Win32::System::Time::SystemTimeToFileTime;
use windows::core::*;

/// Program, what people know it as, and whether it is ours.
const PROGRAMS: [(&str, &str, bool); 6] = [
    ("wincay.exe", "The cards", true), ("wincay-settings.exe", "The settings", true), ("wincay-update.exe", "The update program", true), ("claude-hook.exe", "The line to Claude Code", true),
    ("dwm.exe", "The part of Windows that draws the screen", false), ("explorer.exe", "Windows' taskbar", false),
];
const WEEK_MS: u64 = 7 * 24 * 3600 * 1000;
const MOST: u32 = 10;

/// What is not in the log yet, each at the time when it happened. `old`: the log so far.
pub fn crashes(old: &str) -> Vec<String> {
    let old: Vec<_> = entries(old).into_iter().filter_map(|e| Some((e, ms(&time(e)?)?))).collect();
    let near = |at: u64, most: u64, what: &dyn Fn(&str) -> bool| old.iter().any(|(e, t)| t.abs_diff(at) <= most && what(e));
    let mut all = vec![];
    for c in read(WEEK_MS).unwrap_or_default().iter().rev() {
        let Some((file, name, ours)) = PROGRAMS.iter().find(|p| c.program.as_str().eq_ignore_ascii_case(p.0)) else { continue };
        let Some(at) = ms(&c.at) else { continue };
        if near(at, 0, &|e| e.contains(file)) { continue }
        // A program of ours that could still do it has written down more than Windows knows.
        let told = *ours && near(at, 10_000, &|e| is_problem(e) && (e.contains(CRASHED) || e.contains(ENDED)));
        let mut e = Entry::at(&c.at, if told { ' ' } else { '!' }, "Windows");
        for p in [Part::Text(name), " (".into(), Part::Text(file), Part::Text(if c.hung { ") did not answer any more" } else { ") crashed" })] { e.part(&p); }
        e.detail("Who says so");
        e.part(&"Windows' own list of crashes".into());
        if !c.hung {
            e.detail("Where");
            for p in [Part::Module(c.module), ", place ".into(), Part::Code(c.offset), ", code ".into(), Part::Code(c.code)] { e.part(&p); }
        }
        all.push(e.text().to_string());
    }
    all
}

struct Crash { at: SYSTEMTIME, hung: bool, program: Module, module: Module, code: u32, offset: u32 }

fn ms(t: &SYSTEMTIME) -> Option<u64> { let mut f = FILETIME::default(); unsafe { SystemTimeToFileTime(t, &mut f) }.ok()?; Some(((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) / 10_000) }

struct Owned(EVT_HANDLE);
impl Drop for Owned { fn drop(&mut self) { unsafe { let _ = EvtClose(self.0); } } }

/// The newest first.
fn read(past: u64) -> Result<Vec<Crash>> {
    // Which fields we want. The rest, like the folder of a program, is never even read.
    const FIELDS: [PCWSTR; 6] = [w!("Event/System/TimeCreated/@SystemTime"), w!("Event/System/EventID"), w!("Event/EventData/Data[@Name='AppName']"), w!("Event/EventData/Data[@Name='ModuleName']"), w!("Event/EventData/Data[@Name='ExceptionCode']"), w!("Event/EventData/Data[@Name='FaultingOffset']")];
    let ours = PROGRAMS.map(|p| format!("Data[@Name='AppName']='{}'", p.0)).join(" or ");
    let ask = format!("*[System[Provider[@Name='Application Error' or @Name='Application Hang'] and (EventID=1000 or EventID=1002) and TimeCreated[timediff(@SystemTime) <= {past}]] and EventData[{ours}]]");
    let mut all = vec![];
    unsafe {
        let found = Owned(EvtQuery(None, w!("Application"), &HSTRING::from(ask), EvtQueryChannelPath.0 | EvtQueryReverseDirection.0)?);
        let fields = Owned(EvtCreateRenderContext(Some(&FIELDS), EvtRenderContextValues.0)?);
        loop {
            let (mut one, mut n) = ([0isize; 1], 0);
            if EvtNext(found.0, &mut one, 1000, 0, &mut n).is_err() || n == 0 || all.len() as u32 == MOST { return Ok(all) }
            let event = Owned(EVT_HANDLE(one[0]));
            // Aligned like the values that are written into it.
            let mut buffer = vec![EVT_VARIANT::default(); 256];
            let (mut used, mut count) = (0, 0);
            if EvtRender(Some(fields.0), event.0, EvtRenderEventValues.0, (buffer.len() * size_of::<EVT_VARIANT>()) as u32, Some(buffer.as_mut_ptr().cast()), &mut used, &mut count).is_err() || (count as usize) < FIELDS.len() { continue }
            let text = |i: usize| { let v = &buffer[i]; if v.Type & 0x7f == EvtVarTypeString.0 as u32 && !v.Anonymous.StringVal.is_null() { v.Anonymous.StringVal.to_string().unwrap_or_default() } else { String::new() } };
            let hex = |i: usize| u64::from_str_radix(text(i).trim_start_matches("0x"), 16).unwrap_or(0) as u32;
            let hung = buffer[1].Type & 0x7f == EvtVarTypeUInt16.0 as u32 && buffer[1].Anonymous.UInt16Val == 1002;
            let at = buffer[0].Anonymous.FileTimeVal;
            let mut local = SYSTEMTIME::default();
            let mut utc = SYSTEMTIME::default();
            let _ = windows::Win32::System::Time::FileTimeToSystemTime(&FILETIME { dwLowDateTime: at as u32, dwHighDateTime: (at >> 32) as u32 }, &mut utc);
            let _ = windows::Win32::System::Time::SystemTimeToTzSpecificLocalTime(None, &utc, &mut local);
            // The log only knows whole seconds.
            local.wMilliseconds = 0;
            all.push(Crash { at: local, hung, program: Module::new(text(2).chars()), module: Module::new(text(3).chars()), code: hex(4), offset: hex(5) });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_answers_without_admin_rights() {
        assert!(read(WEEK_MS).is_ok(), "{:?}", read(WEEK_MS).err());
        let all = crashes("");
        assert!(crashes(&all.concat()).is_empty(), "nothing is told twice");
    }
}
