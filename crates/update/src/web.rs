//! Downloads a file with Windows' own WinHTTP, which also knows the proxy of this PC. Nothing about the user or the PC
//! is sent, only the name of the program.
use std::ffi::c_void;
use windows::Win32::Networking::WinHttp::*;
use windows::core::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lost {
    /// No connection, or it broke off.
    Offline,
    /// There is no such file.
    Missing,
    /// It is larger than it may be.
    TooLarge,
}

struct Handle(*mut c_void);
impl Handle { fn new(h: *mut c_void) -> std::result::Result<Self, Lost> { if h.is_null() { Err(Lost::Offline) } else { Ok(Self(h)) } } }
impl Drop for Handle { fn drop(&mut self) { unsafe { let _ = WinHttpCloseHandle(self.0); } } }

/// Milliseconds: finding the server, connecting, sending, and waiting for the next piece.
const PATIENCE: [i32; 4] = [15_000, 15_000, 15_000, 30_000];

/// Whether it is encrypted, the server, its port, and the rest.
fn apart(url: &str) -> Option<(bool, &str, u16, &str)> {
    let (safe, rest) = if let Some(r) = url.strip_prefix("https://") { (true, r) } else { (false, url.strip_prefix("http://")?) };
    if !safe && !cfg!(feature = "probe") { return None }
    let (server, path) = rest.split_at(rest.find('/')?);
    let (name, port) = server.split_once(':').map_or(Some((server, if safe { 443 } else { 80 })), |(n, p)| Some((n, p.parse().ok()?)))?;
    Some((safe, name, port, path))
}

/// `most`: more bytes than that are not accepted. `so_far` hears how many there are already.
pub fn get(url: &str, most: usize, mut so_far: impl FnMut(usize)) -> std::result::Result<Vec<u8>, Lost> {
    let off = |_: Error| Lost::Offline;
    let (safe, server, port, path) = apart(url).ok_or(Lost::Missing)?;
    unsafe {
        let session = Handle::new(WinHttpOpen(w!("Wincay"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
        WinHttpSetTimeouts(session.0, PATIENCE[0], PATIENCE[1], PATIENCE[2], PATIENCE[3]).map_err(off)?;
        let line = Handle::new(WinHttpConnect(session.0, &HSTRING::from(server), port, 0))?;
        let ask = Handle::new(WinHttpOpenRequest(line.0, w!("GET"), &HSTRING::from(path), None, None, std::ptr::null(), if safe { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) }))?;
        // It follows GitHub to where the files are, but never to a place without encryption (WinHTTP's own default).
        WinHttpSendRequest(ask.0, None, None, 0, 0, 0).map_err(off)?;
        WinHttpReceiveResponse(ask.0, std::ptr::null_mut()).map_err(off)?;
        let (mut status, mut size) = (0u32, 4u32);
        WinHttpQueryHeaders(ask.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some((&raw mut status).cast()), &mut size, std::ptr::null_mut()).map_err(off)?;
        match status { 200 => {} 404 => return Err(Lost::Missing), _ => return Err(Lost::Offline) }
        let (mut all, mut piece) = (vec![], vec![0u8; 64 << 10]);
        loop {
            let mut n = 0;
            WinHttpReadData(ask.0, piece.as_mut_ptr().cast(), piece.len() as u32, &mut n).map_err(off)?;
            if n == 0 { return Ok(all) }
            if all.len() + n as usize > most { return Err(Lost::TooLarge) }
            all.extend_from_slice(&piece[..n as usize]);
            so_far(all.len());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_come_apart() {
        assert_eq!(apart("https://github.com/a/b?c"), Some((true, "github.com", 443, "/a/b?c")));
        assert_eq!(apart("https://localhost:8443/x"), Some((true, "localhost", 8443, "/x")));
        for bad in ["github.com/a", "https://github.com", "ftp://a/b", "https://a:b/c"] { assert_eq!(apart(bad), None, "{bad}"); }
        assert_eq!(apart("http://a/b").is_some(), cfg!(feature = "probe"), "never without encryption");
    }
}
