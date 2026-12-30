//! As much of STUN as a browser needs to see that it has reached us: it asks who it is from our side, and we tell it. Both
//! questions and answers are signed with a word that only somebody who has scanned the code can know. RFC 8489 and 8445.
use crate::crypto::{hmac_sha1, same};
use std::net::SocketAddr;

const ASKS: [u8; 2] = [0, 1];
const ANSWERS: [u8; 2] = [1, 1];
const COOKIE: [u8; 4] = [0x21, 0x12, 0xA4, 0x42];
const HEAD: usize = 20;
const USERNAME: u16 = 0x0006;
const SIGNED: u16 = 0x0008;
const YOU_ARE: u16 = 0x0020;
const CHECKSUM: u16 = 0x8028;

/// Whether this is meant for here, and not for the encryption that shares the line.
pub fn is(p: &[u8]) -> bool { p.len() >= HEAD && p[0] < 4 && p[4..8] == COOKIE }

/// What kind of thing comes at which place of the packet.
fn parts(p: &[u8]) -> impl Iterator<Item = (u16, usize, &[u8])> {
    let mut at = HEAD;
    std::iter::from_fn(move || {
        let (kind, n) = (u16::from_be_bytes(p.get(at..at + 2)?.try_into().ok()?), u16::from_be_bytes(p.get(at + 2..at + 4)?.try_into().ok()?) as usize);
        let (here, what) = (at, p.get(at + 4..at + 4 + n)?);
        at += 4 + n.next_multiple_of(4);
        Some((kind, here, what))
    })
}

/// The name and the word belong to us, and are in the code. Gives how the browser calls itself, and what to answer.
pub fn answer(p: &[u8], from: SocketAddr, name: &str, word: &str) -> Option<(String, Vec<u8>)> {
    if p[..2] != ASKS { return None }
    let theirs = parts(p).find(|a| a.0 == USERNAME).and_then(|a| std::str::from_utf8(a.2).ok())?.strip_prefix(name)?.strip_prefix(':')?;
    let (_, at, sign) = parts(p).find(|a| a.0 == SIGNED)?;
    // Whatever comes after the signature is not part of it.
    let mut head = p[..at].to_vec();
    length(&mut head, 24);
    if !same(&hmac_sha1(word.as_bytes(), &head).ok()?, sign) { return None }

    let mut out = [&ANSWERS[..], &[0, 0], &p[4..HEAD]].concat();
    let SocketAddr::V4(from) = from else { return None };
    let port = (from.port() ^ 0x2112).to_be_bytes();
    let ip: Vec<u8> = from.ip().octets().iter().zip(COOKIE).map(|(a, b)| a ^ b).collect();
    add(&mut out, YOU_ARE, &[&[0, 1], &port[..], &ip].concat());
    length(&mut out, 24);
    let sign = hmac_sha1(word.as_bytes(), &out).ok()?;
    add(&mut out, SIGNED, &sign);
    length(&mut out, 8);
    let sum = checksum(&out) ^ 0x5354_554E;
    add(&mut out, CHECKSUM, &sum.to_be_bytes());
    Some((theirs.into(), out))
}

fn add(p: &mut Vec<u8>, kind: u16, what: &[u8]) {
    p.extend(kind.to_be_bytes());
    p.extend((what.len() as u16).to_be_bytes());
    p.extend(what);
}
/// The length in the head already counts what is about to come.
fn length(p: &mut [u8], more: usize) { let n = (p.len() - HEAD + more) as u16; p[2..4].copy_from_slice(&n.to_be_bytes()); }

fn checksum(p: &[u8]) -> u32 {
    !p.iter().fold(!0u32, |c, b| (0..8).fold(c ^ *b as u32, |c, _| c >> 1 ^ if c & 1 == 1 { 0xEDB8_8320 } else { 0 }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asks(user: &str, word: &str) -> Vec<u8> {
        let mut p = [&ASKS[..], &[0, 0], &COOKIE, b"twelve bytes"].concat();
        add(&mut p, USERNAME, user.as_bytes());
        while p.len() % 4 != 0 { p.push(0); }
        length(&mut p, 24);
        let s = hmac_sha1(word.as_bytes(), &p).unwrap();
        add(&mut p, SIGNED, &s);
        p
    }

    #[test]
    fn known_checksum() { assert_eq!(checksum(b"123456789"), 0xCBF4_3926); }

    #[test]
    fn only_who_knows_the_word_gets_an_answer() {
        let from: SocketAddr = "192.168.1.7:5000".parse().unwrap();
        let (who, out) = answer(&asks("me:you42", "word"), from, "me", "word").unwrap();
        assert_eq!(who, "you42");
        assert!(is(&out) && out[..2] == ANSWERS && out[8..20] == *b"twelve bytes");
        let (_, _, at) = parts(&out).find(|a| a.0 == YOU_ARE).unwrap();
        assert_eq!((u16::from_be_bytes([at[2], at[3]]) ^ 0x2112, [at[4] ^ COOKIE[0], at[5] ^ COOKIE[1], at[6] ^ COOKIE[2], at[7] ^ COOKIE[3]]), (5000, [192, 168, 1, 7]));
        assert_eq!(parts(&out).map(|a| a.0).collect::<Vec<_>>(), [YOU_ARE, SIGNED, CHECKSUM]);
        assert_eq!(u16::from_be_bytes([out[2], out[3]]) as usize, out.len() - HEAD);
        for (user, word) in [("me:you42", "another"), ("somebody:you42", "word"), ("me", "word")] { assert!(answer(&asks(user, word), from, "me", "word").is_none(), "{user}"); }
        // Nothing that is cut off or made up may bring us down.
        let whole = asks("me:you42", "word");
        for n in HEAD..whole.len() { assert!(answer(&whole[..n], from, "me", "word").is_none()); }
    }
}
