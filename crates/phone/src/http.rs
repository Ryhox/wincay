//! As much of HTTP as our app needs. One request per line, and then it is closed.
use journal::{Error, Result};
use crate::names::{coded, decoded};
use crate::line::Line;

/// The head of a request is never longer.
const LONGEST: usize = 16 << 10;

#[derive(Debug, Default, PartialEq)]
pub struct Request {
    pub kind: String,
    /// As it was sent, without the signature at its end.
    pub address: String,
    pub path: String,
    query: Vec<(String, String)>,
    pub length: Option<u64>,
    pub agent: String,
    /// Who signs it, its number and the signature.
    pub signed: Option<(String, u64, String)>,
}

impl Request {
    pub fn get(&self, name: &str) -> Option<&str> { self.query.iter().find(|q| q.0 == name).map(|q| q.1.as_str()) }
    pub fn number(&self, name: &str) -> Option<u64> { self.get(name)?.parse().ok() }

    fn parse(head: &str) -> Option<Self> {
        let mut lines = head.split("\r\n");
        let mut first = lines.next()?.split(' ');
        let (kind, whole, version) = (first.next()?, first.next()?, first.next()?);
        if !version.starts_with("HTTP/1.") || !whole.starts_with('/') { return None }
        let (address, sign) = whole.rsplit_once(['?', '&']).and_then(|(a, s)| Some((a, s.strip_prefix("a=")?))).map_or((whole, None), |(a, s)| (a, Some(s)));
        let mut parts = sign.map(|s| s.split('.'));
        let signed = parts.as_mut().and_then(|p| Some((p.next()?.to_string(), p.next()?.parse().ok()?, p.next()?.to_string())));
        let (path, query) = address.split_once('?').unwrap_or((address, ""));
        let mut r = Self { kind: kind.into(), address: address.into(), path: path.into(), signed, ..Default::default() };
        r.query = query.split('&').filter_map(|q| q.split_once('=')).map(|(k, v)| (k.into(), decoded(v))).collect();
        for l in lines {
            let Some((name, v)) = l.split_once(':') else { continue };
            let v = v.trim();
            match name.to_ascii_lowercase().as_str() {
                "content-length" => r.length = Some(v.parse().ok()?),
                "user-agent" => r.agent = v.into(),
                _ => {}
            }
        }
        Some(r)
    }
}

/// Reads the head of a request, and whatever of its body has come along with it.
pub fn read(line: &mut dyn Line) -> Result<(Request, Vec<u8>)> {
    let (mut all, mut part) = (vec![], [0; 2048]);
    loop {
        let n = line.read(&mut part)?;
        if n == 0 { return Err(Error::new("The browser closed the line before it asked for anything")) }
        let from = all.len().saturating_sub(3);
        all.extend_from_slice(&part[..n]);
        if let Some(i) = all[from..].windows(4).position(|w| w == b"\r\n\r\n") {
            let body = all.split_off(from + i + 4);
            let head = std::str::from_utf8(&all[..from + i]).ok().and_then(Request::parse).ok_or(Error::new("The browser asked for something we do not understand"))?;
            return Ok((head, body))
        }
        if all.len() > LONGEST { return Err(Error::new("The browser asked for something far too long")) }
    }
}

/// What every answer says: nothing here is to be shown as a page, and nothing is kept.
const ALWAYS: &str = "X-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nCache-Control: no-store\r\nConnection: close\r\n";

/// Where the app comes from.
const APP: &str = "Access-Control-Allow-Origin: https://wincay.ryhox.dev\r\nAccess-Control-Expose-Headers: Content-Disposition\r\n";
/// What a browser wants to hear before the app may send a file.
pub const MAY: &str = "Access-Control-Allow-Methods: GET, POST\r\nAccess-Control-Allow-Headers: Content-Type\r\nAccess-Control-Allow-Private-Network: true\r\nAccess-Control-Max-Age: 86400\r\n";

pub fn head(line: &mut dyn Line, code: &str, kind: &str, length: Option<u64>, more: &str) -> Result<()> {
    let length = length.map_or(String::new(), |n| format!("Content-Length: {n}\r\n"));
    Ok(line.write_all(format!("HTTP/1.1 {code}\r\nContent-Type: {kind}\r\n{length}{ALWAYS}{APP}{more}\r\n").as_bytes())?)
}

pub fn answer(line: &mut dyn Line, code: &str, kind: &str, body: &[u8], more: &str) -> Result<()> { head(line, code, kind, Some(body.len() as u64), more)?; Ok(line.write_all(body)?) }

/// The name of a phone, as far as its browser tells it. Newer ones no longer say the exact model.
pub fn phone(agent: &str) -> &'static str {
    for (sign, name) in [("iPhone", "iPhone"), ("iPad", "iPad"), ("Android", if agent.contains("Mobile") { "Android phone" } else { "Android tablet" }), ("Macintosh", "Mac or iPad"), ("Windows", "Windows PC")] { if agent.contains(sign) { return name } }
    "Phone"
}

/// The address of a file, ending with its name, because some browsers take that one.
pub fn address(id: u64, name: &str) -> String { format!("/get/{id}/{}", coded(name)) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_a_browser_asks_for() {
        let r = Request::parse("POST /file?to=3&name=a%20b%2Fc.jpg&a=0f.12.ab HTTP/1.1\r\nHost: x\r\ncontent-length: 5\r\nUser-Agent: Mozilla (iPhone; CPU)").unwrap();
        assert_eq!((r.address.as_str(), r.path.as_str(), r.number("to"), r.get("name")), ("/file?to=3&name=a%20b%2Fc.jpg", "/file", Some(3), Some("a b/c.jpg")));
        assert_eq!((r.signed, r.length, phone(&r.agent)), (Some(("0f".into(), 12, "ab".into())), Some(5), "iPhone"));
        let r = Request::parse("GET /live?a=1.2.3 HTTP/1.1").unwrap();
        assert_eq!((r.address.as_str(), r.signed.is_some()), ("/live", true));
        assert_eq!(Request::parse("GET /?b=1 HTTP/1.1").unwrap().signed, None);
        for bad in ["", "GET", "GET / FTP/1", "GET x HTTP/1.1", "POST / HTTP/1.1\r\nContent-Length: -1"] { assert_eq!(Request::parse(bad), None, "{bad}"); }
    }

    #[test]
    fn says_which_phone_it_is() {
        assert_eq!(phone("Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Mobile Safari/537.36"), "Android phone");
        assert_eq!(phone("curl/8"), "Phone");
    }
}
