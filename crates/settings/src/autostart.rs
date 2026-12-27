//! Starting with Windows, through the same list that Windows' own settings show.
use std::path::Path;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::*;
use windows::core::*;

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// Where Windows notes that the user switched a program off.
const APPROVED: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const NAME: PCWSTR = w!("Wincay");

pub fn on() -> bool {
    unsafe {
        let there = RegGetValueW(HKEY_CURRENT_USER, RUN, NAME, RRF_RT_REG_SZ, None, None, None) == ERROR_SUCCESS;
        let (mut state, mut n) = ([0u8; 12], 12u32);
        let known = RegGetValueW(HKEY_CURRENT_USER, APPROVED, NAME, RRF_RT_REG_BINARY, None, Some(state.as_mut_ptr().cast()), Some(&mut n)) == ERROR_SUCCESS;
        // An odd first byte means switched off, in the Task Manager or in Windows' settings.
        there && !(known && state[0] & 1 == 1)
    }
}

pub fn set(on: bool, program: &Path) -> Result<()> {
    unsafe {
        if on {
            let line: Vec<u16> = format!("\"{}\"", program.display()).encode_utf16().chain([0]).collect();
            RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ.0, Some(line.as_ptr().cast()), line.len() as u32 * 2).ok()?;
            // The user just asked for it here, so an older "off" no longer counts.
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED, NAME);
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME);
        }
    }
    Ok(())
}
