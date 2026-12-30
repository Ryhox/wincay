//! Rings when a timer is over, with one of Windows' own alarm sounds. The thread and the sound are only there while
//! it rings.
use kit::settings::Ring;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::Duration;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::SystemInformation::GetWindowsDirectoryW;
use windows::core::*;

/// One short chord. It is 4 seconds long, and the last part of it is silent.
const SOUND: &str = "Media\\Alarm03.wav";
const ROUND: Duration = Duration::from_millis(3800);
/// Nobody is there: it gives up after about 5 minutes.
const MOST: u32 = 80;

/// Rings as long as it exists.
pub struct Bell { _stop: Sender<()> }

impl Bell {
    pub fn ring(how: Ring) -> Option<Self> {
        let times = match how { Ring::Silent => return None, Ring::Twice => 2, Ring::Repeat => MOST };
        let (stop, stopped) = channel::<()>();
        std::thread::spawn(move || {
            let mut windows = [0u16; 260];
            let n = unsafe { GetWindowsDirectoryW(Some(&mut windows)) } as usize;
            let file = HSTRING::from(format!("{}\\{SOUND}", String::from_utf16_lossy(&windows[..n])));
            for _ in 0..times {
                // Without the file Windows plays its own default sound.
                unsafe { let _ = PlaySoundW(&file, None, SND_FILENAME | SND_ASYNC); }
                if stopped.recv_timeout(ROUND) != Err(RecvTimeoutError::Timeout) { break }
            }
            unsafe { let _ = PlaySoundW(PCWSTR::null(), None, SND_FLAGS(0)); }
        });
        Some(Self { _stop: stop })
    }
}
