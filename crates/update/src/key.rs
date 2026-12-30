//! Signatures with Windows' own cryptography: ECDSA with the curve P-256 over a SHA-256 hash. The public half of our key
//! is part of the program, the secret half exists only where releases are made.
use windows::Win32::Security::Cryptography::*;
use windows::core::{Owned, Result};

/// Two numbers of 32 bytes: the public half, and also a signature.
pub type Pair = [u8; 64];
/// The public half and then the secret number.
pub type Secret = [u8; 96];

/// The public half of the key that signs our releases.
pub fn ours() -> Option<Pair> {
    #[cfg(feature = "probe")]
    if let Ok(k) = std::env::var("WINCAY_TEST_KEY") { return from_hex(&k) }
    from_hex(include_str!("key.txt").trim())
}

pub fn to_hex(b: &[u8]) -> String { b.iter().map(|b| format!("{b:02x}")).collect() }

pub fn from_hex<const N: usize>(s: &str) -> Option<[u8; N]> {
    if s.len() != 2 * N || !s.bytes().all(|b| b.is_ascii_hexdigit()) { return None }
    let mut out = [0; N];
    for (i, b) in out.iter_mut().enumerate() { *b = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()?; }
    Some(out)
}

pub fn hash(data: &[u8]) -> Result<[u8; 32]> {
    let mut out = [0; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out).ok()?; }
    Ok(out)
}

/// Windows wants the kind of the key and the length of its numbers in front of them.
fn blob(magic: u32, numbers: &[u8]) -> Vec<u8> { [&magic.to_le_bytes()[..], &32u32.to_le_bytes(), numbers].concat() }

fn import(kind: windows::core::PCWSTR, blob: &[u8]) -> Result<Owned<BCRYPT_KEY_HANDLE>> {
    let mut key = BCRYPT_KEY_HANDLE::default();
    unsafe { BCryptImportKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, None, kind, &mut key, blob, 0).ok()?; Ok(Owned::new(key)) }
}

/// Whether whoever has the secret half of this key has signed exactly this.
pub fn is_signed(data: &[u8], signature: &Pair, by: &Pair) -> bool {
    let check = || -> Result<()> {
        let key = import(BCRYPT_ECCPUBLIC_BLOB, &blob(BCRYPT_ECDSA_PUBLIC_P256_MAGIC, by))?;
        unsafe { BCryptVerifySignature(*key, None, &hash(data)?, signature, BCRYPT_FLAGS::default()).ok() }
    };
    check().is_ok()
}

pub fn sign(data: &[u8], with: &Secret) -> Result<Pair> {
    let key = import(BCRYPT_ECCPRIVATE_BLOB, &blob(BCRYPT_ECDSA_PRIVATE_P256_MAGIC, with))?;
    let (mut out, mut size) = ([0; 64], 0);
    unsafe { BCryptSignHash(*key, None, &hash(data)?, Some(&mut out), &mut size, BCRYPT_FLAGS::default()).ok()?; }
    Ok(out)
}

/// A new key.
pub fn create() -> Result<Secret> {
    let mut key = BCRYPT_KEY_HANDLE::default();
    let (mut out, mut size) = ([0; 104], 0);
    unsafe {
        BCryptGenerateKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, &mut key, 256, 0).ok()?;
        let key = Owned::new(key);
        BCryptFinalizeKeyPair(*key, 0).ok()?;
        BCryptExportKey(*key, None, BCRYPT_ECCPRIVATE_BLOB, Some(&mut out), &mut size, 0).ok()?;
    }
    Ok(out[8..].try_into().unwrap())
}

pub fn public(of: &Secret) -> Pair { of[..64].try_into().unwrap() }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_right_key_and_the_same_text_are_accepted() {
        let (a, b) = (create().unwrap(), create().unwrap());
        let s = sign(b"version 1.0.0", &a).unwrap();
        assert!(is_signed(b"version 1.0.0", &s, &public(&a)));
        assert!(!is_signed(b"version 1.0.1", &s, &public(&a)), "another text");
        assert!(!is_signed(b"version 1.0.0", &s, &public(&b)), "another key");
        assert!(!is_signed(b"version 1.0.0", &[0; 64], &public(&a)));
        assert!(!is_signed(b"version 1.0.0", &s, &[0; 64]), "no key at all");
    }

    #[test]
    fn a_known_hash() {
        assert_eq!(to_hex(&hash(b"abc").unwrap()), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(from_hex::<2>("0aff"), Some([10, 255]));
        for bad in ["", "0af", "0aff0", "0agg", "+1+2"] { assert_eq!(from_hex::<2>(bad), None, "{bad}"); }
    }
}
