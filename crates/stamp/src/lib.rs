//! Writes the resources of a program: the icon, name and version that Task Manager and the file properties show, and
//! the manifest. A resource file is a few fixed bytes in front of each entry, so this needs no resource compiler, and
//! the linker takes it as it is.
use std::{env, fs, path::Path};

/// For programs with windows.
const MANIFEST: &[u8] = include_bytes!("../window.manifest");

/// The flower in every size Windows asks for.
const ICON: &[u8] = include_bytes!("../wincay.ico");

const PRODUCT: &str = "Wincay";
const LICENCE: &str = "Free software under the GNU GPL, version 3 or later";
/// English (United States) in Unicode.
const LANGUAGE: (u16, u16) = (0x0409, 0x04B0);

/// For the build script of a program. `name` is what Task Manager shows, `windows`: it has some.
pub fn program(name: &str, windows: bool) {
    println!("cargo:rerun-if-changed=build.rs");
    // Every resource file begins with an empty entry. Type 16 is the version, 24 a manifest.
    let mut all = entry(0, 0, &[]);
    all.extend(entry(16, 1, &version(name, &env::var("CARGO_PKG_VERSION").unwrap())));
    all.extend(icon(ICON));
    if windows { all.extend(entry(24, 1, MANIFEST)); }
    let to = Path::new(&env::var("OUT_DIR").unwrap()).join("program.res");
    fs::write(&to, all).unwrap();
    println!("cargo:rustc-link-arg-bins={}", to.display());
}

/// An icon file is a list of pictures. In a program each picture is an entry of its own (type 3), and the list (type 14)
/// names their numbers instead of their places in the file. The list is number 1, which the windows ask for.
fn icon(file: &[u8]) -> Vec<u8> {
    let count = u16::from_le_bytes([file[4], file[5]]);
    let (mut list, mut all) = (file[..6].to_vec(), vec![]);
    for (number, line) in (1..=count).zip(file[6..].as_chunks::<16>().0) {
        let [size, at] = [8, 12].map(|i| u32::from_le_bytes(line[i..i + 4].try_into().unwrap()) as usize);
        all.extend(entry(3, number, &file[at..at + size]));
        list.extend(&line[..12]);
        list.extend(number.to_le_bytes());
    }
    all.extend(entry(14, 1, &list));
    all
}

fn entry(kind: u16, number: u16, data: &[u8]) -> Vec<u8> {
    let mut e = vec![];
    for n in [data.len() as u32, 32] { e.extend(n.to_le_bytes()); }
    for n in [0xFFFF, kind, 0xFFFF, number] { e.extend(n.to_le_bytes()); }
    e.extend([0; 16]);
    e.extend(data);
    pad(&mut e);
    e
}

fn version(name: &str, number: &str) -> Vec<u8> {
    let mut parts = number.split('.').map(|n| n.parse::<u16>().unwrap_or(0));
    let mut next = || parts.next().unwrap_or(0) as u32;
    let (high, low) = (next() << 16 | next(), next() << 16);
    // VS_FIXEDFILEINFO: signature, layout, file version, product version, flags, Windows NT, program.
    let fixed: Vec<u8> = [0xFEEF_04BD, 0x0001_0000, high, low, high, low, 0x3F, 0, 0x0004_0004, 1, 0, 0, 0].iter().flat_map(|n: &u32| n.to_le_bytes()).collect();
    let texts = [("FileDescription", name), ("ProductName", PRODUCT), ("FileVersion", number), ("ProductVersion", number), ("LegalCopyright", LICENCE)];
    let texts = texts.map(|(key, text)| { let t = wide(text); block(key, 1, t.len() / 2, &t, &[]) });
    let (language, code) = LANGUAGE;
    let table = block(&format!("{language:04X}{code:04X}"), 1, 0, &[], &texts);
    let translation: Vec<u8> = [language, code].iter().flat_map(|n| n.to_le_bytes()).collect();
    block("VS_VERSION_INFO", 0, fixed.len(), &fixed, &[
        block("StringFileInfo", 1, 0, &[], &[table]),
        block("VarFileInfo", 1, 0, &[], &[block("Translation", 0, translation.len(), &translation, &[])]),
    ])
}

/// One block of the version. `count` is the length of the value: in characters for text, else in bytes.
fn block(key: &str, text: u16, count: usize, value: &[u8], inner: &[Vec<u8>]) -> Vec<u8> {
    let mut b = vec![0; 2];
    for n in [count as u16, text] { b.extend(n.to_le_bytes()); }
    b.extend(wide(key));
    pad(&mut b);
    b.extend(value);
    for i in inner { pad(&mut b); b.extend(i); }
    let all = b.len() as u16;
    b[..2].copy_from_slice(&all.to_le_bytes());
    b
}

fn wide(s: &str) -> Vec<u8> { s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect() }

fn pad(b: &mut Vec<u8>) { b.resize(b.len().next_multiple_of(4), 0); }
