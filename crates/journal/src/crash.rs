//! Crashes and hangs. A broken program does as little as possible: it asks for no memory, writes the most important
//! lines first, and only then looks who called whom.
use crate::entry::Entry;
use crate::file::{CRASHED, ENDED};
use crate::{LOG, names, steps};
use std::fmt::Write;
use std::panic::PanicHookInfo;
use windows::Win32::Foundation::*;
use windows::Win32::System::Diagnostics::Debug::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Threading::*;
use windows::core::PCWSTR;

/// How many calls are written down.
const DEEP: usize = 14;

/// The processor wants this at an even place.
#[repr(align(16))]
struct Registers(CONTEXT);

pub fn watch() {
    std::panic::set_hook(Box::new(panicked));
    unsafe { SetUnhandledExceptionFilter(Some(crashed)); }
}

/// Our own code gave up, for example because a list was shorter than it thought.
fn panicked(info: &PanicHookInfo) {
    let mut now = Registers(CONTEXT::default());
    unsafe { RtlCaptureContext(&mut now.0); }
    write(CRASHED, " because of a mistake in our code", &now, |e| {
        e.detail("Why");
        let _ = e.write_str(safe(info.payload_as_str().unwrap_or("it did not say")));
        if let Some(at) = info.location() { e.place(at); }
    });
}

/// Everything that is not a mistake Rust notices: a wrong address, no room for more calls, a broken driver.
unsafe extern "system" fn crashed(p: *const EXCEPTION_POINTERS) -> i32 {
    let (record, context) = unsafe { (&*(*p).ExceptionRecord, Registers(*(*p).ContextRecord)) };
    write(CRASHED, " below our code", &context, |e| {
        e.detail("Why");
        let code = record.ExceptionCode;
        let _ = write!(e, "{} (0x{:08X})", match code {
            EXCEPTION_ACCESS_VIOLATION => "it used memory that is not there",
            EXCEPTION_STACK_OVERFLOW => "too many calls inside each other",
            EXCEPTION_ILLEGAL_INSTRUCTION => "a command the processor does not know",
            EXCEPTION_IN_PAGE_ERROR => "a file or a drive was gone while it was being read",
            _ => "Windows stopped it",
        }, code.0);
        e.detail("Where");
        frame(e, record.ExceptionAddress as u64);
    });
    // Windows writes its own report as well.
    0
}

/// The window thread has not answered for too long. `again`: the program was already started anew.
pub fn hung(thread: u32, again: bool) {
    let mut there = Registers(CONTEXT { ContextFlags: CONTEXT_FULL_AMD64, ..Default::default() });
    unsafe {
        if let Ok(t) = OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT, false, thread) { SuspendThread(t); let _ = GetThreadContext(t, &mut there.0); }
    }
    write(ENDED, if again { ": it did not answer for 2 seconds, so it was started again" } else { ": it did not answer for 2 seconds" }, &there, |_| {});
}

fn write(word: &'static str, rest: &str, at: &Registers, details: impl FnOnce(&mut Entry)) {
    let Some(log) = LOG.get() else { return };
    let mut e = Entry::new('!', log.program);
    let _ = e.write_str(word).and_then(|_| e.write_str(rest));
    details(&mut e);
    e.state();
    steps::before(&mut e);
    log.file.append(e.text(), false);
    // From here on something may go wrong again. What is most important is already written.
    let mut e = Entry::empty();
    callers(&mut e, at);
    log.file.append(e.text(), false);
}

/// Goes from one call to the one before it, with what the compiler wrote down for exactly that.
fn callers(e: &mut Entry, at: &Registers) {
    let _ = e.write_str("    Called from:");
    let (mut c, mut lines, mut last, mut same) = (Registers(at.0), 0, None, 0);
    for _ in 0..200 {
        if c.0.Rip == 0 || lines == DEEP { break }
        let place = names::module(c.0.Rip);
        // A function that calls itself is one line, however often it did.
        if place.name.is_some() && place.name == last { same += 1; } else {
            more(e, &mut same);
            if !place.says_nothing() { let _ = e.write_str("\n        "); place.write(e); (lines, last) = (lines + 1, place.name); }
        }
        unsafe {
            let mut base = 0;
            let f = RtlLookupFunctionEntry(c.0.Rip, &mut base, None);
            if f.is_null() {
                // A function without anything of its own on the stack: the way back lies right on top.
                let Some(back) = read(c.0.Rsp) else { break };
                (c.0.Rip, c.0.Rsp) = (back, c.0.Rsp + 8);
            } else {
                let (mut data, mut frame) = (std::ptr::null_mut(), 0);
                RtlVirtualUnwind(RTL_VIRTUAL_UNWIND_HANDLER_TYPE(0), base, c.0.Rip, f, &mut c.0, &mut data, &mut frame, None);
            }
        }
    }
    more(e, &mut same);
}

fn more(e: &mut Entry, same: &mut u32) { if *same > 0 { let _ = write!(e, "  (and {same} more times)"); *same = 0; } }

fn read(at: u64) -> Option<u64> { (at != 0 && at % 8 == 0).then(|| unsafe { std::ptr::read_volatile(at as *const u64) }) }

fn frame(e: &mut Entry, at: u64) { names::module(at).write(e); }

/// Which program or library lies at an address, and where it begins.
pub fn module_at(at: u64) -> Option<(HMODULE, [u16; 260], usize)> {
    unsafe {
        let mut m = HMODULE::default();
        GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, PCWSTR(at as _), &mut m).ok()?;
        let mut path = [0; 260];
        let n = GetModuleFileNameW(Some(m), &mut path) as usize;
        Some((m, path, n.min(259)))
    }
}

/// The words of a mistake may quote what we were working on, for example a song title. Everything from the first
/// quotation on is left out, except where Rust quotes itself.
fn safe(says: &str) -> &str {
    const OWN: [&str; 6] = ["`Option::unwrap()`", "`None`", "`Result::unwrap()`", "`Result::unwrap_err()`", "`Err`", "`Ok`"];
    let mut at = 0;
    while let Some(i) = says[at..].find(['`', '"', '\'', '\u{201c}', '\u{2018}']).map(|i| at + i) {
        match OWN.iter().find(|o| says[i..].starts_with(**o)) { Some(o) => at = i + o.len(), None => return says[..i].trim_end() }
    }
    says
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mistake_never_quotes_what_we_were_working_on() {
        for (says, told) in [
            ("index out of bounds: the len is 3 but the index is 7", "index out of bounds: the len is 3 but the index is 7"),
            ("end byte index 5 is not a char boundary; it is inside 'ü' (bytes 4..6) of `My secret song`", "end byte index 5 is not a char boundary; it is inside"),
            ("called `Result::unwrap()` on an `Err` value: Error(\"a \\\"title\\\"\", line: 1)", "called `Result::unwrap()` on an `Err` value: Error("),
            ("called `Option::unwrap()` on a `None` value", "called `Option::unwrap()` on a `None` value"),
        ] { assert_eq!(safe(says), told); }
    }
}
