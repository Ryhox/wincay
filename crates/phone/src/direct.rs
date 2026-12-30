//! The direct way from a web page to this PC: WebRTC, which browsers have for video calls. A secure page may use it to reach a
//! device at home, also in Safari, where nothing else can. Normally both sides find each other through a server. Here the code
//! does that: it says where this PC is and what its certificate looks like, and the page makes our answer up by itself. The
//! idea comes from libp2p's "WebRTC Direct". Three things lie on top of each other: STUN (stun.rs) for "can you hear me", DTLS
//! for the encryption, and SCTP for channels in which nothing gets lost.
use crate::crypto::{sealed, sha256, unsealed};
use crate::hub::{base64, hex};
use crate::line::{PIECE, Piece, Pipe, Wire};
use crate::stun;
use bytes::Bytes;
use dcsctp::api::{DcSctpSocket, Message, Options, PpId, SendOptions, SocketEvent, SocketTime, StreamId, ZERO_CHECKSUM_ALTERNATE_ERROR_DETECTION_METHOD_LOWER_LAYER_DTLS};
use dimpl::{Config, Dtls, DtlsCertificate, Output};
use journal::{Error, Noted, Result};
use std::collections::HashMap;
use std::io::ErrorKind;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// More phones, and more channels of one phone, would be somebody who wants to do harm.
const PHONES: usize = 32;
const CHANNELS: usize = 32;
/// Packets are read in one go before anything is answered.
const BURST: usize = 32;
/// Room of the socket, for a moment in which we are busy.
const ROOM: i32 = 4 << 20;
/// So much of one channel lies ready to go out, so that several channels take turns.
const READY: usize = 512 << 10;
/// A browser asks every few seconds whether we are still there. After so long without a word it is gone.
const SILENCE: Duration = Duration::from_secs(20);

/// What a message is: an agreement about a channel, text, or data.
const ABOUT: PpId = PpId(50);
const TEXT: PpId = PpId(51);
const DATA: PpId = PpId(53);
const OPENS: u8 = 3;
const OPENED: &[u8] = &[2];

/// The door for web pages, until it is dropped. `print`: how a page recognises our certificate.
pub struct Direct { pub print: String, shut: Arc<AtomicBool>, bell: Arc<Bell> }
impl Drop for Direct { fn drop(&mut self) { self.shut.store(true, Ordering::SeqCst); self.bell.ring(); } }

/// Wakes the thread that waits for packets, with an empty one.
struct Bell { socket: UdpSocket, to: SocketAddr, sleeps: AtomicBool }
impl Bell { fn ring(&self) { if self.sleeps.swap(false, Ordering::SeqCst) { let _ = self.socket.send_to(&[], self.to); } } }

type Serve = Arc<dyn Fn(Wire) + Send + Sync>;

/// `keep`: where the certificate stays, so that a phone that has scanned the code once finds us again. `serve` answers one
/// request, on a thread of its own.
pub fn open(socket: UdpSocket, keep: &Path, serve: impl Fn(Wire) + Send + Sync + 'static) -> Result<Direct> {
    let cert = certificate(keep)?;
    let print = sha256(&cert.certificate)?;
    let port = socket.local_addr()?.port();
    wide(&socket);
    let config = rules()?;
    let bell = Arc::new(Bell { socket: socket.try_clone()?, to: (Ipv4Addr::LOCALHOST, port).into(), sleeps: true.into() });
    let door = Direct { print: base64(&print), shut: Arc::default(), bell: bell.clone() };
    let print = hex(&print);
    let (shut, serve) = (door.shut.clone(), Arc::new(serve));
    std::thread::Builder::new().stack_size(crate::STACK * 4).spawn(move || Desk { socket, cert, config: Arc::new(config), name: format!("wincay{}", &print[..16]), word: print[16..].into(), phones: HashMap::new(), bell, shut, serve, waits: None }.run())?;
    Ok(door)
}

fn rules() -> Result<Config> {
    // The browser asked for an answer from here before the encryption began, so it does not have to show twice that it is there.
    Config::builder().use_server_cookie(false).with_crypto_provider(str0m_wincrypto::dimpl_crypto_provider()).build().map_err(|_| Error::new("Windows' cryptography does not fit the direct way"))
}

/// Without enough room packets get lost, and everything slows down.
fn wide(s: &UdpSocket) {
    use std::os::windows::io::AsRawSocket;
    use windows::Win32::Networking::WinSock::{SO_RCVBUF, SO_SNDBUF, SOCKET, SOL_SOCKET, setsockopt};
    for what in [SO_RCVBUF, SO_SNDBUF] { unsafe { setsockopt(SOCKET(s.as_raw_socket() as usize), SOL_SOCKET, what, Some(&ROOM.to_ne_bytes())); } }
}

/// Always the same one, because its fingerprint is in the code. Only this user of Windows can read the file.
fn certificate(keep: &Path) -> Result<DtlsCertificate> {
    let read = || { let all = unsealed(&std::fs::read(keep).ok()?).ok()?; let (n, rest) = all.split_first_chunk::<4>()?; let (c, k) = rest.split_at_checked(u32::from_le_bytes(*n) as usize)?; Some(DtlsCertificate { certificate: c.to_vec(), private_key: k.to_vec() }) };
    if let Some(c) = read() { return Ok(c) }
    let new = str0m_wincrypto::default_provider().dtls_provider.generate_certificate().ok_or(Error::new("Windows could not make a certificate for phones"))?;
    let all = [&(new.certificate.len() as u32).to_le_bytes()[..], &new.certificate, &new.private_key].concat();
    sealed(&all).and_then(|s| Ok(std::fs::write(keep, s)?)).noted("The certificate for phones could not be saved, so they need a new code after the next start");
    Ok(new)
}

/// The thread that has the socket. It sleeps until a packet comes, or until a connection wants to do something by itself.
struct Desk { socket: UdpSocket, cert: DtlsCertificate, config: Arc<Config>, name: String, word: String, phones: HashMap<SocketAddr, Phone>, bell: Arc<Bell>, shut: Arc<AtomicBool>, serve: Serve, waits: Option<Duration> }

impl Desk {
    fn run(mut self) {
        let mut buffer = vec![0; 2048];
        while !self.shut.load(Ordering::SeqCst) {
            // From here on whoever has something new rings, so nothing can be missed between looking and sleeping.
            self.bell.sleeps.store(true, Ordering::SeqCst);
            let (mut next, now) = (None, Instant::now());
            let (socket, bell, serve) = (&self.socket, &self.bell, &self.serve);
            self.phones.retain(|to, p| p.talk(now, &|d| { let _ = socket.send_to(d, to); }, bell, serve).is_some_and(|t| { next = Some(next.map_or(t, |n: Instant| n.min(t))); true }));
            self.hear(&mut buffer, next.map(|t| t.saturating_duration_since(Instant::now())));
            self.bell.sleeps.store(false, Ordering::SeqCst);
        }
        // Without a word the pages would wait for us for seconds.
        for (to, p) in &mut self.phones { p.leave(&|d| { let _ = self.socket.send_to(d, to); }); }
    }

    /// Waits for a packet, and takes those that have come with it.
    fn hear(&mut self, buffer: &mut [u8], wait: Option<Duration>) {
        // Windows takes nothing below a millisecond, and telling it the same again costs time.
        let wait = wait.map(|w| Duration::from_millis(w.as_millis() as u64 + 1));
        if wait != self.waits { let _ = self.socket.set_read_timeout(wait); self.waits = wait; }
        for i in 0..BURST {
            if i == 1 { let _ = self.socket.set_nonblocking(true); }
            match self.socket.recv_from(buffer) {
                Ok((0, _)) => {}
                Ok((n, from)) => self.take(&buffer[..n], from),
                // Windows says this about a phone that has left. It is not about the socket.
                Err(e) if e.kind() == ErrorKind::ConnectionReset => {}
                Err(_) => break,
            }
        }
        let _ = self.socket.set_nonblocking(false);
    }

    fn take(&mut self, packet: &[u8], from: SocketAddr) {
        if stun::is(packet) {
            // Only a page that knows our certificate knows the name and the word.
            let Some((who, answer)) = stun::answer(packet, from, &self.name, &self.word) else { return };
            if self.phones.get(&from).is_none_or(|p| p.name != who) {
                if self.phones.len() >= PHONES && !self.phones.contains_key(&from) { return }
                self.phones.insert(from, Phone::new(who, self.config.clone(), self.cert.clone()));
            }
            let _ = self.socket.send_to(&answer, from);
        }
        let Some(p) = self.phones.get_mut(&from) else { return };
        p.heard = Instant::now();
        if !stun::is(packet) && !p.take(packet) { self.phones.remove(&from); }
    }
}

struct Phone { name: String, begun: Instant, heard: Instant, safe: Dtls, line: Option<Box<dyn DcSctpSocket>>, channels: HashMap<u16, Arc<Pipe>>, buffer: Vec<u8> }
impl Drop for Phone { fn drop(&mut self) { for p in self.channels.values() { p.gone(); } } }

impl Phone {
    fn new(name: String, config: Arc<Config>, cert: DtlsCertificate) -> Self {
        let now = Instant::now();
        let mut safe = Dtls::new_auto(config, cert, now);
        // Before this it is not ready for a packet and would panic, and the first one can already be waiting.
        let _ = safe.handle_timeout(now);
        Self { name, begun: now, heard: now, safe, line: None, channels: HashMap::new(), buffer: vec![0; 2048] }
    }

    /// False: this one has to begin again.
    fn take(&mut self, packet: &[u8]) -> bool {
        // Once it is connected, a packet that makes no sense is no reason to end anything: anybody can send one. Before that the
        // library may be left without a state, and would panic at the next packet.
        self.safe.handle_packet(packet).is_ok() || self.line.is_some()
    }

    /// Does everything that can be done now, and says when it wants to go on. None: it is gone.
    fn talk(&mut self, now: Instant, send: &dyn Fn(&[u8]), bell: &Arc<Bell>, serve: &Serve) -> Option<Instant> {
        if now > self.heard + SILENCE { return None }
        self.safe.handle_timeout(now).ok()?;
        let mut next = self.unpack(send)?;
        while let Some(line) = &mut self.line {
            line.advance_time(SocketTime::zero() + self.begun.elapsed());
            self.hear(bell, serve)?;
            self.fill();
            let mut quiet = true;
            while let Some(e) = self.line.as_mut()?.poll_event() {
                match e {
                    SocketEvent::SendPacket(p) => { quiet = false; self.safe.send_application_data(&p).ok()?; next = self.unpack(send)?; }
                    SocketEvent::OnIncomingStreamReset(all) => { quiet = false; self.close(&all); }
                    SocketEvent::OnClosed() | SocketEvent::OnAborted(..) => return None,
                    _ => {}
                }
            }
            if quiet { let t = self.line.as_ref()?.poll_timeout(); if t != SocketTime::infinite_future() { next = next.min(self.begun + (t - SocketTime::zero())); } break }
        }
        Some(next.min(self.heard + SILENCE))
    }

    fn leave(&mut self, send: &dyn Fn(&[u8])) {
        let Some(line) = &mut self.line else { return };
        line.close();
        while let Some(e) = line.poll_event() { if let SocketEvent::SendPacket(p) = e { let _ = self.safe.send_application_data(&p); } }
        let _ = self.safe.close();
        self.unpack(send);
    }

    /// Sends what is encrypted, and passes on what has been decrypted.
    fn unpack(&mut self, send: &dyn Fn(&[u8])) -> Option<Instant> {
        loop {
            match self.safe.poll_output(&mut self.buffer) {
                Output::Packet(p) => send(p),
                Output::ApplicationData(d) => if let Some(l) = &mut self.line { l.handle_input(Bytes::copy_from_slice(d)); },
                // Its certificate says nothing. Who it is shows in the channel, where every request is signed with the key from the code.
                Output::Connected => self.line = Some(dcsctp::new_socket("", &Options { max_message_size: PIECE, max_receiver_window_buffer_size: 2 << 20, zero_checksum_alternate_error_detection_method: ZERO_CHECKSUM_ALTERNATE_ERROR_DETECTION_METHOD_LOWER_LAYER_DTLS, ..Options::default() })),
                Output::Timeout(t) => return Some(t),
                Output::CloseNotify | Output::BufferTooSmall { .. } => return None,
                _ => {}
            }
        }
    }

    /// What has arrived. None: this is no page of ours.
    fn hear(&mut self, bell: &Arc<Bell>, serve: &Serve) -> Option<()> {
        let line = self.line.as_mut()?;
        while let Some(m) = line.get_next_message() {
            let id = m.stream_id.0;
            match (m.ppid, self.channels.get(&id)) {
                (ABOUT, None) if m.payload.first() == Some(&OPENS) && self.channels.len() < CHANNELS => {
                    line.send(Message::new(m.stream_id, ABOUT, Bytes::from_static(OPENED)), &SendOptions::default()).ok()?;
                    let bell = bell.clone();
                    let pipe = Pipe::new(move || bell.ring());
                    self.channels.insert(id, pipe.clone());
                    let (serve, wire) = (serve.clone(), Wire::new(pipe));
                    std::thread::Builder::new().stack_size(crate::STACK).spawn(move || serve(wire)).ok()?;
                }
                (TEXT, Some(p)) => p.further(),
                (DATA, Some(p)) => if !p.came(m.payload.into()) { return None },
                _ => {}
            }
        }
        Some(())
    }

    /// Gives the channels what they have to send, as far as there is room.
    fn fill(&mut self) {
        let Some(line) = &mut self.line else { return };
        self.channels.retain(|id, pipe| {
            let id = StreamId(*id);
            let over = pipe.send(|p| {
                if line.buffered_amount(id) >= READY { return false }
                let (kind, data) = match p { Piece::Data(d) => (DATA, Bytes::copy_from_slice(d)), Piece::Further => (TEXT, Bytes::from_static(b"+")), Piece::Last => (TEXT, Bytes::from_static(b".")) };
                line.send(Message::new(id, kind, data), &SendOptions::default()).is_ok()
            });
            // Closing it would throw away what still waits there.
            !(over && line.buffered_amount(id) == 0 && line.reset_streams(&[id]).is_ok())
        });
    }

    /// The page has closed channels, or all of them. A channel is only free again once we have closed our side as well.
    fn close(&mut self, all: &[StreamId]) {
        let ids: Vec<u16> = if all.is_empty() { self.channels.keys().copied().collect() } else { all.iter().map(|i| i.0).collect() };
        for id in ids { if let Some(p) = self.channels.remove(&id) { p.gone(); if let Some(l) = &mut self.line { let _ = l.reset_streams(&[StreamId(id)]); } } }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Both { phone: Phone, page: Dtls, bell: Arc<Bell>, serve: Serve }
    impl Both {
        fn new(cert: &DtlsCertificate) -> Self {
            let (config, now) = (Arc::new(rules().unwrap()), Instant::now());
            let mut page = Dtls::new_auto(config.clone(), cert.clone(), now);
            page.set_active(true);
            page.handle_timeout(now).unwrap();
            let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
            let to = socket.local_addr().unwrap();
            Self { phone: Phone::new("test".into(), config, cert.clone()), page, bell: Arc::new(Bell { socket, to, sleeps: false.into() }), serve: Arc::new(|_| {}) }
        }
        /// What the page wants to send now.
        fn says(&mut self) -> Vec<Vec<u8>> {
            let (mut all, mut buffer) = (vec![], vec![0; 2048]);
            while let Output::Packet(p) = self.page.poll_output(&mut buffer) { all.push(p.to_vec()); }
            all
        }
        /// Lets the phone work, and gives its answer to the page. False: it is gone.
        fn answers(&mut self) -> bool {
            let all = std::cell::RefCell::new(vec![]);
            let lives = self.phone.talk(Instant::now(), &|d| all.borrow_mut().push(d.to_vec()), &self.bell, &self.serve).is_some();
            for p in all.into_inner() { let _ = self.page.handle_packet(&p); }
            lives
        }
    }

    fn cert() -> DtlsCertificate { str0m_wincrypto::default_provider().dtls_provider.generate_certificate().unwrap() }

    #[test]
    fn a_packet_can_come_at_once() {
        let mut b = Both::new(&cert());
        // Nobody has let it work before the first one is there, and that one comes twice.
        for p in b.says() { assert!(b.phone.take(&p)); assert!(b.phone.take(&p)); }
        for _ in 0..8 { assert!(b.answers()); for p in b.says() { assert!(b.phone.take(&p)); } }
        assert!(b.phone.line.is_some(), "connected");
    }

    #[test]
    fn broken_packets_do_no_harm() {
        let (cert, mut seed) = (cert(), std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos() as u64 | 1);
        println!("seed {seed}");
        let mut dice = |n: usize| { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; (seed % n.max(1) as u64) as usize };
        for _ in 0..300 {
            let mut b = Both::new(&cert);
            // It breaks in one of the steps until it is connected, or after that.
            let at = dice(6);
            'one: for step in 0..6 {
                let mut all = b.says();
                if all.is_empty() { all.push(vec![23, 254, 253, 0, 1]); }
                for p in all {
                    if step >= at {
                        for _ in 0..1 + dice(4) {
                            let mut p = p.clone();
                            for _ in 0..dice(5) { let i = dice(p.len()); p[i] = dice(256) as u8; }
                            if dice(3) == 0 { p.truncate(dice(p.len())); }
                            if !b.phone.take(&p) { break 'one }
                        }
                    }
                    if !b.phone.take(&p) { break 'one }
                }
                if !b.answers() { break }
            }
        }
    }
}
