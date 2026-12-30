//! Ends the program if it hangs. The cards are child windows of the taskbar, so Windows links our input with
//! Explorer's, and a frozen card would freeze the taskbar too. Better no card than no taskbar.
use crate::again;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Threading::*;

/// Far more than any of our work takes (a few milliseconds).
const LIMIT_MS: i64 = 2000;

/// Nobody notices less than this. More is worth a line in the log.
const SLOW: Duration = Duration::from_millis(150);

static TIMER: OnceLock<isize> = OnceLock::new();
/// The thread that works, to see where it got stuck.
static THREAD: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn hung(_: PTP_CALLBACK_INSTANCE, _: *mut core::ffi::c_void, _: PTP_TIMER) {
    static CALLED: AtomicBool = AtomicBool::new(false);
    // The second call only comes if the log or the new start got stuck as well.
    if !CALLED.swap(true, Ordering::Relaxed) { journal::hung(THREAD.load(Ordering::Relaxed), again::start()); }
    unsafe { let _ = TerminateProcess(GetCurrentProcess(), 1); }
}

/// Exists while the window thread is working. Costs nothing while it waits for messages.
pub struct Busy { timer: PTP_TIMER, since: Instant, what: &'static str }

impl Busy {
    /// `what`: the reason, for the log.
    pub fn start(what: &'static str) -> Self {
        THREAD.store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);
        let timer = PTP_TIMER(*TIMER.get_or_init(|| unsafe { CreateThreadpoolTimer(Some(hung), None, None).map_or(0, |t| t.0) }));
        let due = (-LIMIT_MS * 10_000) as u64;
        if timer.0 != 0 { unsafe { SetThreadpoolTimer(timer, Some(&FILETIME { dwLowDateTime: due as u32, dwHighDateTime: (due >> 32) as u32 }), 1000, None) } }
        Self { timer, since: Instant::now(), what }
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        if self.timer.0 != 0 { unsafe { SetThreadpoolTimer(self.timer, None, 0, None) } }
        let took = self.since.elapsed();
        if took > SLOW { journal::note!("The cards were busy for ", took.as_millis() as u32, " ms, because of this: ", self.what); }
    }
}
