//! Ends the program if it hangs. The cards are child windows of the taskbar, so Windows links our input with
//! Explorer's, and a frozen card would freeze the taskbar too. Better no card than no taskbar.
use crate::ending;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Threading::*;

/// Far more than any of our work takes (a few milliseconds).
const LIMIT_MS: i64 = 2000;

static TIMER: OnceLock<isize> = OnceLock::new();

unsafe extern "system" fn hung(_: PTP_CALLBACK_INSTANCE, _: *mut core::ffi::c_void, _: PTP_TIMER) {
    static CALLED: AtomicBool = AtomicBool::new(false);
    // The second call only comes if the note or the new start got stuck as well.
    if !CALLED.swap(true, Ordering::Relaxed) { ending::note(if ending::start_again() { "it hung for 2 seconds and was started again" } else { "it hung for 2 seconds" }); }
    unsafe { let _ = TerminateProcess(GetCurrentProcess(), 1); }
}

/// Exists while the window thread is working. Costs nothing while it waits for messages.
pub struct Busy(PTP_TIMER);

impl Busy {
    pub fn start() -> Self {
        let timer = PTP_TIMER(*TIMER.get_or_init(|| unsafe { CreateThreadpoolTimer(Some(hung), None, None).map_or(0, |t| t.0) }));
        let due = (-LIMIT_MS * 10_000) as u64;
        if timer.0 != 0 { unsafe { SetThreadpoolTimer(timer, Some(&FILETIME { dwLowDateTime: due as u32, dwHighDateTime: (due >> 32) as u32 }), 1000, None) } }
        Self(timer)
    }
}

impl Drop for Busy {
    fn drop(&mut self) { if self.0.0 != 0 { unsafe { SetThreadpoolTimer(self.0, None, 0, None) } } }
}
