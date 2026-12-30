//! Names of files that come from a phone. Nobody may use one to get out of the folder they belong into.

/// Longer ones make trouble in many programs. In letters.
const LONGEST: usize = 180;

/// The name as Windows takes it, without any folder in it.
pub fn safe(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = last.chars().map(|c| if c.is_control() || "<>:\"|?*".contains(c) || is_hidden(c) { '_' } else { c }).collect();
    let clean = clean.trim().trim_end_matches(['.', ' ']);
    if clean.is_empty() { return "File".into() }
    let (stem, end) = split(clean);
    let room = LONGEST.saturating_sub(end.chars().count());
    let short: String = stem.chars().take(room).collect();
    // Windows still keeps these names for devices, whatever comes after the first dot.
    let first = short.split('.').next().unwrap_or_default().trim_end().to_uppercase();
    let device = matches!(&first[..], "CON" | "PRN" | "AUX" | "NUL") || first.len() == 4 && (first.starts_with("COM") || first.starts_with("LPT")) && first.ends_with(|c: char| c.is_ascii_digit());
    format!("{}{short}{end}", if device { "_" } else { "" })
}

/// Letters that nobody sees, but that turn the rest of the name around: a program could look like a picture.
fn is_hidden(c: char) -> bool { matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}') }

/// The folders and the name of a file inside a folder. The first one is the folder itself.
pub fn path(of: &str) -> Vec<String> { of.split(['/', '\\']).filter(|p| !p.is_empty() && *p != "." && *p != "..").map(safe).collect() }

/// The name without its ending, and the ending with its dot. A name that begins with a dot has none.
fn split(name: &str) -> (&str, &str) { match name.rfind('.') { Some(i) if i > 0 && name.len() - i <= 16 => name.split_at(i), _ => (name, "") } }

/// "photo.jpg", "photo (1).jpg", "photo (2).jpg"
pub fn numbered(name: &str, n: usize) -> String { let (stem, end) = split(name); if n == 0 { name.into() } else { format!("{stem} ({n}){end}") } }

/// What a browser is told the file is called, whatever letters are in it (RFC 6266).
pub fn for_browser(name: &str) -> String {
    let plain: String = name.chars().map(|c| if c.is_ascii() && !c.is_control() && !"\"\\%".contains(c) { c } else { '_' }).collect();
    format!("attachment; filename=\"{plain}\"; filename*=UTF-8''{}", coded(name))
}

/// For an address.
pub fn coded(s: &str) -> String { s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect() }

pub fn decoded(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_gets_out_of_the_folder() {
        for (bad, good) in [("../../evil.exe", "evil.exe"), ("C:\\Windows\\a.dll", "a.dll"), ("a.txt:stream", "a.txt_stream"), ("..", "File"), ("", "File"), ("  ", "File"), ("a. . ", "a"),
            ("con", "_con"), ("NUL.txt", "_NUL.txt"), ("com1.tar.gz", "_com1.tar.gz"), ("console.log", "console.log"), ("a\nb?.jpg", "a_b_.jpg"), ("gpj.\u{202E}exe", "gpj._exe"), ("Müller & Söhne.pdf", "Müller & Söhne.pdf"), (".htaccess", ".htaccess")] { assert_eq!(safe(bad), good, "{bad:?}"); }
        assert_eq!(path("Trip/../..\\a/./b.jpg"), ["Trip", "a", "b.jpg"]);
        assert_eq!(path("/etc/passwd"), ["etc", "passwd"]);
    }

    #[test]
    fn long_names_keep_their_ending() {
        let n = safe(&format!("{}.jpeg", "ü".repeat(400)));
        assert_eq!((n.chars().count(), n.ends_with(".jpeg")), (LONGEST, true));
    }

    #[test]
    fn a_second_one_gets_a_number() {
        assert_eq!([numbered("a.tar.gz", 0), numbered("a.jpg", 1), numbered("README", 2), numbered(".env", 1)], ["a.tar.gz", "a (1).jpg", "README (2)", ".env (1)"]);
    }

    #[test]
    fn addresses_keep_every_letter() {
        for s in ["a b.jpg", "Müller & Söhne 100%.pdf", "日本.txt", "a+b=c?.x"] { assert_eq!(decoded(&coded(s)), s); }
        assert_eq!(decoded("100%"), "100%");
        assert_eq!(decoded("%zz%4"), "%zz%4");
        assert_eq!(for_browser("ü\".txt"), "attachment; filename=\"__.txt\"; filename*=UTF-8''%C3%BC%22.txt");
    }
}
