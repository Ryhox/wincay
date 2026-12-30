//! `update.txt`: the version, every file with its size and hash, and the signature over all of that. The version is
//! signed as well, so nobody can pass an old release off as a new one.
use crate::key::{self, Pair, Secret};
use crate::version::Version;

/// How the list is written. A program that does not know it leaves it alone.
const FORMAT: &str = "wincay 1";
const SIGNATURE: &str = "signature ";
/// More than all of ours together, by far.
const MOST: u64 = 64 << 20;

#[derive(Clone, Debug, PartialEq)]
pub struct File { pub name: String, pub size: u64, pub hash: [u8; 32] }

#[derive(Clone, Debug, PartialEq)]
pub struct List { pub version: Version, pub files: Vec<File> }

/// Only a name, never a way to somewhere else.
fn is_plain(name: &str) -> bool {
    let ends = [".exe", ".txt"].iter().any(|e| name.len() > e.len() && name.ends_with(e));
    ends && !name.starts_with('.') && name.len() < 40 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
}

impl List {
    /// None: it was not signed with this key, or makes no sense.
    pub fn read(text: &str, by: &Pair) -> Option<Self> {
        let (signed, last) = text.trim_end().rsplit_once('\n')?;
        let signature = key::from_hex(last.trim_end().strip_prefix(SIGNATURE)?)?;
        let signed = format!("{signed}\n");
        if !key::is_signed(signed.as_bytes(), &signature, by) { return None }
        let mut lines = signed.lines();
        if lines.next()? != FORMAT { return None }
        let version = lines.next()?.strip_prefix("version ")?.parse().ok()?;
        let files = lines.map(|l| {
            let mut words = l.strip_prefix("file ")?.split(' ');
            let f = File { name: words.next()?.into(), size: words.next()?.parse().ok()?, hash: key::from_hex(words.next()?)? };
            (is_plain(&f.name) && words.next().is_none()).then_some(f)
        }).collect::<Option<Vec<_>>>()?;
        let all = files.iter().try_fold(0u64, |sum, f| sum.checked_add(f.size))?;
        (files.iter().any(|f| f.name == crate::CARDS) && all <= MOST).then_some(Self { version, files })
    }

    pub fn write(&self, with: &Secret) -> windows::core::Result<String> {
        let mut t = format!("{FORMAT}\nversion {}\n", self.version);
        for f in &self.files { t += &format!("file {} {} {}\n", f.name, f.size, key::to_hex(&f.hash)); }
        let signature = key::sign(t.as_bytes(), with)?;
        Ok(format!("{t}{SIGNATURE}{}\n", key::to_hex(&signature)))
    }

    /// The size of all files in one piece.
    pub fn size(&self) -> u64 { self.files.iter().map(|f| f.size).sum() }

    /// Takes the files apart again. None: one of them is not what was signed.
    pub fn split<'a>(&'a self, mut all: &'a [u8]) -> Option<Vec<(&'a File, &'a [u8])>> {
        if all.len() as u64 != self.size() { return None }
        self.files.iter().map(|f| {
            let one;
            (one, all) = all.split_at(f.size as usize);
            f.is(one).then_some((f, one))
        }).collect()
    }
}

impl File {
    pub fn new(name: &str, data: &[u8]) -> windows::core::Result<Self> { Ok(Self { name: name.into(), size: data.len() as u64, hash: key::hash(data)? }) }
    /// Whether this is exactly the file that was signed.
    pub fn is(&self, data: &[u8]) -> bool { data.len() as u64 == self.size && key::hash(data).is_ok_and(|h| h == self.hash) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(names: &[&str]) -> List { List { version: "1.2.3".parse().unwrap(), files: names.iter().map(|n| File::new(n, n.as_bytes()).unwrap()).collect() } }

    #[test]
    fn what_was_signed_comes_back_and_nothing_else() {
        let k = key::create().unwrap();
        let (by, l) = (key::public(&k), list(&["wincay.exe", "LICENSE.txt"]));
        let t = l.write(&k).unwrap();
        assert_eq!(List::read(&t, &by), Some(l.clone()));
        assert_eq!(List::read(&t.replace('\n', "\r\n"), &by), None, "changed on the way");
        assert_eq!(List::read(&t.replace("1.2.3", "9.2.3"), &by), None, "an old release as a new one");
        assert_eq!(List::read(&t, &key::public(&key::create().unwrap())), None);
        for bad in ["", "\n", "wincay 1\nversion 1.2.3\n", &t[..t.len() / 2]] { assert_eq!(List::read(bad, &by), None); }
        let all = b"wincay.exeLICENSE.txt";
        assert_eq!(l.split(all).unwrap()[1].1, b"LICENSE.txt");
        assert!(l.split(b"wincay.exeLICENSE.tx!").is_none() && l.split(&all[1..]).is_none() && l.split(b"").is_none());
    }

    #[test]
    fn no_file_gets_anywhere_else() {
        let k = key::create().unwrap();
        for bad in ["..\\wincay.exe", "a/b.exe", "C:x.exe", ".exe", "a.dll", "a b.exe", "..exe", ""] {
            assert_eq!(List::read(&list(&["wincay.exe", bad]).write(&k).unwrap(), &key::public(&k)), None, "{bad}");
        }
        assert_eq!(List::read(&list(&["other.exe"]).write(&k).unwrap(), &key::public(&k)), None, "without the cards it is no update");
    }
}
