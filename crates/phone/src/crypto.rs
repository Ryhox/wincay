//! Windows' own cryptography, as the page needs it.
use journal::Result;
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::*;

pub fn random<const N: usize>() -> Result<[u8; N]> {
    let mut out = [0; N];
    unsafe { BCryptGenRandom(None, &mut out, BCRYPT_USE_SYSTEM_PREFERRED_RNG).ok()?; }
    Ok(out)
}

fn hash<const N: usize>(kind: BCRYPT_ALG_HANDLE, key: Option<&[u8]>, data: &[u8]) -> Result<[u8; N]> {
    let mut out = [0; N];
    unsafe { BCryptHash(kind, key, data, &mut out).ok()?; }
    Ok(out)
}

pub fn sha256(data: &[u8]) -> Result<[u8; 32]> { hash(BCRYPT_SHA256_ALG_HANDLE, None, data) }
pub fn hmac(key: &[u8], data: &[u8]) -> Result<[u8; 32]> { hash(BCRYPT_HMAC_SHA256_ALG_HANDLE, Some(key), data) }

/// Only because browsers want it for "can you hear me". Nothing secret hangs on it.
pub fn hmac_sha1(key: &[u8], data: &[u8]) -> Result<[u8; 20]> { hash(BCRYPT_HMAC_SHA1_ALG_HANDLE, Some(key), data) }

/// Takes the same time wherever the first difference is.
pub fn same(a: &[u8], b: &[u8]) -> bool { a.len() == b.len() && a.iter().zip(b).fold(0, |d, (a, b)| d | (a ^ b)) == 0 }

/// Only this user of Windows can open it again.
pub fn sealed(data: &[u8]) -> Result<Vec<u8>> { dpapi(data, |i, o| unsafe { CryptProtectData(i, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, o) }) }
pub fn unsealed(data: &[u8]) -> Result<Vec<u8>> { dpapi(data, |i, o| unsafe { CryptUnprotectData(i, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, o) }) }

fn dpapi(data: &[u8], f: impl Fn(&CRYPT_INTEGER_BLOB, &mut CRYPT_INTEGER_BLOB) -> windows::core::Result<()>) -> Result<Vec<u8>> {
    let (given, mut out) = (CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr().cast_mut() }, CRYPT_INTEGER_BLOB::default());
    f(&given, &mut out)?;
    // Safe: Windows has just made it, and it is ours to give back.
    unsafe { let all = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec(); LocalFree(Some(HLOCAL(out.pbData.cast()))); Ok(all) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(b: &[u8]) -> String { b.iter().map(|b| format!("{b:02x}")).collect() }

    #[test]
    fn known_results() {
        assert_eq!(hex(&sha256(b"abc").unwrap()[..8]), "ba7816bf8f01cfea");
        // RFC 4231, the second example.
        assert_eq!(hex(&hmac(b"Jefe", b"what do ya want for nothing?").unwrap()), "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
    }

    #[test]
    fn what_is_sealed_can_be_opened_again() {
        let s = sealed(b"secret").unwrap();
        assert!(!s.windows(6).any(|w| w == b"secret"));
        assert_eq!(unsealed(&s).unwrap(), b"secret");
        assert!(unsealed(b"something else").is_err());
    }

    #[test]
    fn compares_all_of_it() {
        assert!(same(b"ab", b"ab") && !same(b"ab", b"ac") && !same(b"ab", b"abc"));
    }
}
