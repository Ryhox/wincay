//! Makes the files of a release. `pack <folder with our programs> <where to>` writes the signed list and all files in one
//! piece; the secret key comes from the environment as WINCAY_UPDATE_KEY. `pack key` creates a key, once.
use std::path::Path;
use update::list::{File, List};
use update::{key, own};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::core::{Result, w};

const FILES: [&str; 6] = [update::CARDS, update::SETTINGS, "claude-hook.exe", update::PROGRAM, "LICENSE.txt", "CREDITS.txt"];

fn pack(from: &Path, to: &Path) -> std::result::Result<(), String> {
    let secret = std::env::var("WINCAY_UPDATE_KEY").ok().and_then(|k| key::from_hex(k.trim())).ok_or("WINCAY_UPDATE_KEY is missing or is not a key")?;
    let ours = key::ours().ok_or("there is no public key yet, see `pack key`")?;
    let (mut files, mut all) = (vec![], vec![]);
    for name in FILES {
        let data = std::fs::read(from.join(name)).map_err(|e| format!("{name}: {e}"))?;
        files.push(File::new(name, &data).map_err(|e| e.to_string())?);
        all.extend(data);
    }
    let list = List { version: own(), files };
    let text = list.write(&secret).map_err(|e| e.to_string())?;
    // Exactly what every copy out there will do with it.
    let read = List::read(&text, &ours).ok_or("the secret key does not belong to the public one in key.txt")?;
    read.split(&all).ok_or("the files do not fit the list")?;
    for (name, data) in [("update.txt", text.as_bytes()), ("update.bin", &all[..])] { std::fs::write(to.join(name), data).map_err(|e| format!("{name}: {e}"))?; }
    println!("version {}, {} files, {} bytes", list.version, list.files.len(), all.len());
    Ok(())
}

/// Puts the secret half into the clipboard, so that it stands in no file and no terminal. It stays out of the history
/// of the clipboard and is not sent to other devices.
fn copy(secret: &str) -> Result<()> {
    unsafe {
        let hold = |bytes: &[u8]| -> Result<HANDLE> {
            let m = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), GlobalLock(m).cast(), bytes.len());
            let _ = GlobalUnlock(m);
            Ok(HANDLE(m.0))
        };
        OpenClipboard(None)?;
        let done = (|| {
            EmptyClipboard()?;
            let text: Vec<u8> = secret.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            for (kind, data) in [(w!("ExcludeClipboardContentFromMonitorProcessing"), [0u8; 4]), (w!("CanIncludeInClipboardHistory"), [0; 4]), (w!("CanUploadToCloudClipboard"), [0; 4])] {
                SetClipboardData(RegisterClipboardFormatW(kind), Some(hold(&data)?))?;
            }
            SetClipboardData(CF_UNICODETEXT.0 as u32, Some(hold(&text)?))?;
            Ok(())
        })();
        let _ = CloseClipboard();
        done
    }
}

fn create() -> std::result::Result<(), String> {
    let at = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/key.txt");
    let old = std::fs::read_to_string(&at).unwrap_or_default();
    if key::from_hex::<64>(old.trim()).is_some() { return Err(format!("{} already has a key. With another one nobody who has Wincay gets updates any more, so delete it by hand if that is really what you want.", at.display())) }
    let secret = key::create().map_err(|e| e.to_string())?;
    copy(&key::to_hex(&secret)).map_err(|e| e.to_string())?;
    std::fs::write(&at, key::to_hex(&key::public(&secret)) + "\n").map_err(|e| e.to_string())?;
    println!("The public half is in {}.", at.display());
    println!("The secret half is in your clipboard. Paste it into your password manager, and into a new secret with the name WINCAY_UPDATE_KEY:");
    println!("https://github.com/Ryhox/wincay/settings/environments");
    println!("If it gets lost, no copy out there can be updated any more.");
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match &args[..] {
        [k] if k == "key" => create(),
        [from, to] => pack(Path::new(from), Path::new(to)),
        _ => Err("pack <folder with our programs> <where to>, or pack key".into()),
    };
    if let Err(e) = done { eprintln!("{e}"); std::process::exit(1) }
}
