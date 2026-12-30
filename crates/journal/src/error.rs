//! An error that knows the line in our code where it came up. `?` turns every error of Windows into one.
use std::panic::Location;
use windows::Win32::Foundation::{E_FAIL, WIN32_ERROR};
use windows::core::HRESULT;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Debug)]
pub struct Error {
    pub code: HRESULT,
    /// In our own words, when Windows has none for it.
    pub says: Option<&'static str>,
    pub at: &'static Location<'static>,
}

impl Error {
    #[track_caller]
    pub fn new(says: &'static str) -> Self { Self { code: E_FAIL, says: Some(says), at: Location::caller() } }
    /// Something that is not there, which is often quite normal.
    #[track_caller]
    pub fn empty() -> Self { Self { code: HRESULT(0), says: Some("there is nothing"), at: Location::caller() } }
    pub fn is_empty(&self) -> bool { self.code.0 == 0 }
}

/// Only the number is kept. The text of an error may say more about the PC than we want to know.
impl From<windows::core::Error> for Error {
    #[track_caller]
    fn from(e: windows::core::Error) -> Self { Self { code: e.code(), says: None, at: Location::caller() } }
}

impl From<HRESULT> for Error {
    #[track_caller]
    fn from(code: HRESULT) -> Self { Self { code, says: None, at: Location::caller() } }
}

impl From<std::io::Error> for Error {
    #[track_caller]
    fn from(e: std::io::Error) -> Self {
        let says = e.raw_os_error().is_none().then_some("reading or writing failed");
        Self { code: e.raw_os_error().map_or(E_FAIL, |n| WIN32_ERROR(n as u32).to_hresult()), says, at: Location::caller() }
    }
}

/// Windows itself calls some of our functions and wants its own kind of error back.
impl From<Error> for windows::core::Error { fn from(e: Error) -> Self { e.code.into() } }

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { write!(f, "{} at {}:{}", self.says.map_or_else(|| format!("{:#010x}", self.code.0), Into::into), self.at.file(), self.at.line()) }
}
impl std::error::Error for Error {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_knows_the_line_where_it_came_up() {
        fn low() -> windows::core::Result<()> { Err(E_FAIL.into()) }
        let line = line!() + 1;
        fn middle() -> Result<()> { low()?; Ok(()) }
        fn top() -> Result<()> { middle()?; Ok(()) }
        let e = top().unwrap_err();
        assert_eq!((e.at.line(), e.code), (line, E_FAIL));
        assert!(e.at.file().ends_with("error.rs"));
    }

    #[test]
    fn what_a_file_was_called_is_forgotten() {
        let e = Error::from(std::fs::read("C:/Users/Somebody/secret plan.txt").unwrap_err());
        assert!(!format!("{e} {e:?}").contains("secret"), "{e:?}");
        assert_eq!(e.code.0 as u32 >> 16, 0x8007);
    }
}
