//! The connection between people who write in one notebook. It stays in the local network.
//!
//! The host shows a code of ten characters. Whoever joins types it, and it never travels: both
//! sides prove to each other that they know it (SPAKE2) and agree on new keys that encrypt every
//! message (ChaCha20-Poly1305). Whoever listens or stands in between learns nothing to try codes
//! on later: every guess takes a connection of its own, and the host slows those down. Without
//! the code nothing can be read, changed or replayed. Only addresses of the local network are
//! let in, one attempt at a time.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use sha2::{Digest, Sha256};
use spake2::{Ed25519Group, Identity, Password, Spake2};
use zeroize::Zeroizing;

/// Where a host answers those who look for one. Notebooks travel on a port that Windows picks.
const FIND_PORT: u16 = 47_615;
const ASK: &[u8] = b"NoteTypeSys live 1?";
const ANSWER: &[u8] = b"NoteTypeSys live 1!";
/// The first 24 bytes of every version are this and 16 random ones, so that both sides can tell
/// when the other speaks another version. Version 1 let a listener try codes: never go back to it.
const MAGIC: &[u8; 8] = b"NTSLIVE2";
/// What both sides send to agree on a key: which side it is, and a point on the curve.
const SHARE: usize = 33;
/// Shown on both sides, translated by the interface.
pub const OTHER_VERSION: &str =
    "The other computer has a different version of NoteTypeSys. Update both, then try again.";
/// Without I, L, O and U, which look like something else.
const LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const CODE_LEN: usize = 10;
const CHUNK: usize = 256 * 1024;
const TAG: usize = 16;
/// The largest message, for a notebook with everything in it.
const MAX_MESSAGE: usize = 1024 * 1024 * 1024;
/// What an unknown sender may say before the code is checked.
const MAX_HELLO: usize = 256;
const MAX_PEOPLE: usize = 8;
/// Messages that may wait for a slow connection before it is given up.
const MAX_WAITING: usize = 512;
const PATIENCE: Duration = Duration::from_secs(5);

/// How long someone with three wrong codes is not listened to.
const TRY_AGAIN: Duration = Duration::from_secs(20);
/// A connection that says nothing for this long is gone. Both sides say something more often.
const SILENCE: Duration = Duration::from_secs(20);
const BEAT: Duration = Duration::from_secs(5);

pub type Wake = Arc<dyn Fn() + Send + Sync>;

pub enum Event {
    /// Someone got in, or this side did.
    Joined(u32, String),
    Said(u32, Vec<u8>),
    Left(u32),
    /// Someone with another version of the app tried to get in. This is said once.
    OtherVersion,
}

/// A new code, such as `7KQ2M-XR9TD`. It has 50 random bits.
pub fn new_code() -> Result<String, String> {
    let mut raw = [0u8; CODE_LEN];
    getrandom::getrandom(&mut raw).map_err(|e| e.to_string())?;
    let mut code: String = raw
        .iter()
        .map(|b| LETTERS[usize::from(b % 32)] as char)
        .collect();
    code.insert(CODE_LEN / 2, '-');
    Ok(code)
}

/// The code as typed, in the one way it is used. `None` if it cannot be one.
pub fn read_code(typed: &str) -> Option<String> {
    let code: String = typed
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| match c.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        })
        .collect();
    let known = code.bytes().all(|b| LETTERS.contains(&b));
    (known && code.len() == CODE_LEN).then_some(code)
}

/// One direction of a connection. Every message has its own number, so none can be repeated,
/// left out or swapped.
struct Lock {
    cipher: ChaCha20Poly1305,
    count: u64,
}

impl Lock {
    fn new(secret: &[u8; 32], direction: &[u8]) -> Self {
        let mut hash = Sha256::new();
        hash.update(secret);
        hash.update(direction);
        let key = Zeroizing::new(<[u8; 32]>::from(hash.finalize()));
        Self {
            cipher: ChaCha20Poly1305::new(Key::from_slice(&*key)),
            count: 0,
        }
    }

    fn nonce(&mut self) -> Nonce {
        let mut n = [0u8; 12];
        n[4..].copy_from_slice(&self.count.to_be_bytes());
        self.count += 1;
        *Nonce::from_slice(&n)
    }

    fn close(&mut self, plain: &[u8], last: u8) -> Option<Vec<u8>> {
        let nonce = self.nonce();
        let aad = &[last];
        self.cipher
            .encrypt(&nonce, Payload { msg: plain, aad })
            .ok()
    }

    fn open(&mut self, sealed: &[u8], last: u8) -> Option<Vec<u8>> {
        let nonce = self.nonce();
        let aad = &[last];
        self.cipher
            .decrypt(&nonce, Payload { msg: sealed, aad })
            .ok()
    }
}

/// This side's half of the agreement on a key, and what the other side needs of it.
fn begin(code: &str, host: bool) -> (Spake2<Ed25519Group>, Vec<u8>) {
    let code = Password::new(code);
    let guest_id = Identity::new(b"NoteTypeSys live guest");
    let host_id = Identity::new(b"NoteTypeSys live host");
    if host {
        Spake2::start_b(&code, &guest_id, &host_id)
    } else {
        Spake2::start_a(&code, &guest_id, &host_id)
    }
}

/// What both sides have in common if, and only if, they used the same code and nobody changed
/// a byte on the way.
struct Agreed {
    to_host: Lock,
    to_guest: Lock,
    guest_proof: [u8; 32],
    host_proof: [u8; 32],
}

fn agree(
    half: Spake2<Ed25519Group>,
    their_share: &[u8],
    guest_hello: &[u8; 24],
    host_hello: &[u8; 24],
) -> Option<Agreed> {
    let key = Zeroizing::new(half.finish(their_share).ok()?);
    let mut hash = Sha256::new();
    hash.update(b"NoteTypeSys live 2");
    hash.update(&*key);
    hash.update(guest_hello);
    hash.update(host_hello);
    let secret = Zeroizing::new(<[u8; 32]>::from(hash.finalize()));
    let proof = |who: &[u8]| {
        Sha256::new()
            .chain_update(secret.as_slice())
            .chain_update(who)
            .finalize()
            .into()
    };
    Some(Agreed {
        to_host: Lock::new(&secret, b"to host"),
        to_guest: Lock::new(&secret, b"to guest"),
        guest_proof: proof(b"guest knows the code"),
        host_proof: proof(b"host knows the code"),
    })
}

/// Looks at every byte, so that the time it takes says nothing.
fn same(a: &[u8; 32], b: &[u8; 32]) -> bool {
    a.iter().zip(b).fold(0, |d, (a, b)| d | (a ^ b)) == 0
}

fn send(to: &mut impl Write, lock: &mut Lock, message: &[u8]) -> Option<()> {
    let mut rest = message;
    loop {
        let (now, later) = rest.split_at(rest.len().min(CHUNK));
        rest = later;
        let last = u8::from(rest.is_empty());
        let sealed = lock.close(now, last)?;
        let mut head = [last; 5];
        head[1..].copy_from_slice(&u32::try_from(sealed.len()).ok()?.to_be_bytes());
        to.write_all(&head).ok()?;
        to.write_all(&sealed).ok()?;
        if last == 1 {
            return to.flush().ok();
        }
    }
}

fn receive(from: &mut impl Read, lock: &mut Lock, most: usize) -> Option<Vec<u8>> {
    let mut message = Vec::new();
    loop {
        let mut head = [0u8; 5];
        from.read_exact(&mut head).ok()?;
        let len = u32::from_be_bytes(head[1..].try_into().ok()?) as usize;
        // The length is not secret yet, so it must not reserve more than a piece can have.
        if !(TAG..=CHUNK + TAG).contains(&len) || message.len() + len > most + TAG {
            return None;
        }
        let mut sealed = vec![0u8; len];
        from.read_exact(&mut sealed).ok()?;
        message.extend(lock.open(&sealed, head[0])?);
        match head[0] {
            1 => return Some(message),
            // Pieces without content would go on for ever.
            0 if len > TAG => {}
            _ => return None,
        }
    }
}

fn is_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => a.is_private() || a.is_loopback() || a.is_link_local(),
        IpAddr::V6(a) => match a.to_ipv4_mapped() {
            Some(a) => is_local(IpAddr::V4(a)),
            None => a.is_loopback() || (a.segments()[0] & 0xfe00) == 0xfc00,
        },
    }
}

/// Reads with one deadline for all of it, so that nobody can hold the door open.
struct Before<'a>(&'a TcpStream, Instant);

impl Read for Before<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let left = self.1.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        self.0.set_read_timeout(Some(left))?;
        self.0.read(buf)
    }
}

struct Keys {
    write: Lock,
    read: Lock,
    /// The name of the other side.
    name: String,
}

#[derive(Debug, PartialEq, Eq)]
enum Refused {
    /// The other side has another version of the app.
    Version,
    /// The code is not the same, or the connection was disturbed.
    Code,
}

fn greet(stream: &TcpStream, code: &str, name: &str, host: bool) -> Result<Keys, Refused> {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_write_timeout(Some(PATIENCE));
    let mut from = Before(stream, Instant::now() + PATIENCE);
    let mut to = stream;
    let mut mine = [0u8; 24];
    mine[..8].copy_from_slice(MAGIC);
    getrandom::getrandom(&mut mine[8..]).map_err(|_| Refused::Code)?;
    let mut theirs = [0u8; 24];
    to.write_all(&mine)
        .and_then(|()| from.read_exact(&mut theirs))
        .map_err(|_| Refused::Code)?;
    if !theirs.starts_with(MAGIC) {
        return Err(if theirs.starts_with(&MAGIC[..7]) {
            Refused::Version
        } else {
            Refused::Code
        });
    }
    prove(&mut from, &mut to, code, name, host, &mine, &theirs).ok_or(Refused::Code)
}

/// Both sides show that they know the code, without showing the code.
fn prove(
    from: &mut impl Read,
    to: &mut impl Write,
    code: &str,
    name: &str,
    host: bool,
    mine: &[u8; 24],
    theirs: &[u8; 24],
) -> Option<Keys> {
    let (half, share) = begin(code, host);
    to.write_all(&share).ok()?;
    let mut their_share = [0u8; SHARE];
    from.read_exact(&mut their_share).ok()?;
    let named = short_name(name);
    let mut proof = [0u8; 32];
    // The host proves nothing to someone who has not shown that they know the code.
    let (mut write, mut read) = if host {
        let k = agree(half, &their_share, theirs, mine)?;
        from.read_exact(&mut proof).ok()?;
        if !same(&proof, &k.guest_proof) {
            return None;
        }
        to.write_all(&k.host_proof).ok()?;
        (k.to_guest, k.to_host)
    } else {
        let k = agree(half, &their_share, mine, theirs)?;
        to.write_all(&k.guest_proof).ok()?;
        from.read_exact(&mut proof).ok()?;
        if !same(&proof, &k.host_proof) {
            return None;
        }
        (k.to_host, k.to_guest)
    };
    send(to, &mut write, named.as_bytes())?;
    let hello = receive(from, &mut read, MAX_HELLO)?;
    let name = short_name(&String::from_utf8(hello).ok()?);
    Some(Keys { write, read, name })
}

fn short_name(name: &str) -> String {
    let clean = name.trim().chars().filter(|c| !c.is_control());
    let name: String = clean.take(40).collect();
    if name.is_empty() {
        "Guest".into()
    } else {
        name
    }
}

struct Peer {
    out: mpsc::SyncSender<Arc<Vec<u8>>>,
    stream: TcpStream,
}

type Peers = Arc<Mutex<HashMap<u32, Peer>>>;

fn held(peers: &Peers) -> std::sync::MutexGuard<'_, HashMap<u32, Peer>> {
    peers.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Net {
    /// Where the host can be reached.
    pub addr: SocketAddr,
    peers: Peers,
    events: mpsc::Receiver<Event>,
    stop: Arc<AtomicBool>,
}

/// Reads and writes on their own threads, so that nothing ever waits for the network.
fn attach(
    id: u32,
    stream: TcpStream,
    mut keys: Keys,
    peers: &Peers,
    tx: &mpsc::Sender<Event>,
    wake: &Wake,
) -> Option<()> {
    let (out, waiting) = mpsc::sync_channel::<Arc<Vec<u8>>>(MAX_WAITING);
    let mut to = stream.try_clone().ok()?;
    let mut from = std::io::BufReader::new(stream.try_clone().ok()?);
    stream.set_read_timeout(Some(SILENCE)).ok()?;
    stream.set_write_timeout(Some(SILENCE)).ok()?;
    let name = keys.name.clone();
    held(peers).insert(id, Peer { out, stream });
    let _ = tx.send(Event::Joined(id, name));
    wake();
    let mut write = keys.write;
    std::thread::spawn(move || {
        loop {
            let message = match waiting.recv_timeout(BEAT) {
                Ok(m) => m,
                Err(mpsc::RecvTimeoutError::Timeout) => Arc::default(),
                Err(_) => break,
            };
            if send(&mut to, &mut write, &message).is_none() {
                break;
            }
        }
        let _ = to.shutdown(std::net::Shutdown::Both);
    });
    let (peers, tx, wake) = (peers.clone(), tx.clone(), wake.clone());
    std::thread::spawn(move || {
        while let Some(message) = receive(&mut from, &mut keys.read, MAX_MESSAGE) {
            // An empty one only says that the other side is still there.
            if !message.is_empty() {
                if tx.send(Event::Said(id, message)).is_err() {
                    break;
                }
                wake();
            }
        }
        if let Some(p) = held(&peers).remove(&id) {
            let _ = p.stream.shutdown(std::net::Shutdown::Both);
        }
        let _ = tx.send(Event::Left(id));
        wake();
    });
    Some(())
}

impl Net {
    pub fn host(code: &str, name: &str, wake: Wake) -> Result<Self, String> {
        let code = read_code(code).ok_or("This is not a code")?;
        let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).map_err(|e| e.to_string())?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let addr = SocketAddr::new(own_address(), port);
        let (tx, events) = mpsc::channel();
        let (peers, stop) = (Peers::default(), Arc::new(AtomicBool::new(false)));
        answer(port, stop.clone());
        let (doors, closed, name) = (peers.clone(), stop.clone(), name.to_owned());
        std::thread::spawn(move || {
            let mut next = 1;
            let mut told = false;
            // Who did not know the code three times waits, so that nobody can keep the others out.
            let mut failed: HashMap<IpAddr, (u8, Instant)> = HashMap::new();
            while !closed.load(Ordering::Relaxed) {
                let Ok((stream, from)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                };
                failed.retain(|_, (_, at)| at.elapsed() < TRY_AGAIN);
                if !is_local(from.ip())
                    || failed.get(&from.ip()).is_some_and(|(n, _)| *n >= 3)
                    || held(&doors).len() >= MAX_PEOPLE
                    || stream.set_nonblocking(false).is_err()
                {
                    continue;
                }
                match greet(&stream, &code, &name, true) {
                    Ok(keys) => {
                        attach(next, stream, keys, &doors, &tx, &wake);
                        next += 1;
                    }
                    // Trying codes is slow.
                    Err(why) => {
                        if why == Refused::Version && !told {
                            told = true;
                            let _ = tx.send(Event::OtherVersion);
                            wake();
                        }
                        std::thread::sleep(Duration::from_secs(1));
                        let tries = failed.get(&from.ip()).map_or(0, |(n, _)| *n);
                        failed.insert(from.ip(), (tries + 1, Instant::now()));
                    }
                }
            }
        });
        Ok(Self {
            addr,
            peers,
            events,
            stop,
        })
    }

    /// Connects to the host with this code: at `address`, or wherever one answers. This waits.
    pub fn join(code: &str, address: &str, name: &str, wake: Wake) -> Result<Self, String> {
        let code = read_code(code).ok_or("A code has ten letters and digits.")?;
        let hosts = if address.trim().is_empty() {
            find()
        } else {
            let a = address.trim().parse::<SocketAddr>();
            vec![a.map_err(|_| "The address looks like 192.168.1.20:50123.")?]
        };
        if hosts.is_empty() {
            return Err("No shared notebook found in this network. Try the address shown on the other computer.".into());
        }
        let mut refused = None;
        for addr in hosts.into_iter().filter(|a| is_local(a.ip())) {
            let Ok(stream) = TcpStream::connect_timeout(&addr, PATIENCE) else {
                continue;
            };
            let keys = match greet(&stream, &code, name, false) {
                Ok(keys) => keys,
                Err(why) => {
                    // With several hosts, one that knew this version and not the code says more.
                    if refused != Some(Refused::Code) {
                        refused = Some(why);
                    }
                    continue;
                }
            };
            let (tx, events) = mpsc::channel();
            let peers = Peers::default();
            attach(0, stream, keys, &peers, &tx, &wake).ok_or("The connection broke off.")?;
            return Ok(Self {
                addr,
                peers,
                events,
                stop: Arc::default(),
            });
        }
        Err(match refused {
            Some(Refused::Code) => "The code is not right.",
            Some(Refused::Version) => OTHER_VERSION,
            None => "The other computer does not answer. Its firewall may be in the way.",
        }
        .into())
    }

    /// Sends to one person, or to all. Whoever is too slow to keep up is let go.
    pub fn send(&self, to: Option<u32>, message: Vec<u8>) {
        let message = Arc::new(message);
        for (id, p) in held(&self.peers).iter() {
            if to.is_none_or(|t| t == *id) && p.out.try_send(message.clone()).is_err() {
                let _ = p.stream.shutdown(std::net::Shutdown::Both);
            }
        }
    }

    pub fn next(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }
}

impl Drop for Net {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // The writers send what waits, then close.
        held(&self.peers).clear();
    }
}

/// This computer's address in the local network. Nothing is sent to find it.
fn own_address() -> IpAddr {
    let ask = || {
        let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
        s.connect((Ipv4Addr::new(192, 168, 0, 1), 9)).ok()?;
        s.local_addr().ok()
    };
    ask().map_or(IpAddr::V4(Ipv4Addr::LOCALHOST), |a| a.ip())
}

/// Tells those who look for a host in this network the port, and nothing else.
fn answer(port: u16, stop: Arc<AtomicBool>) {
    // Taken by another window: joining by address still works.
    let Ok(socket) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, FIND_PORT)) else {
        return;
    };
    let _ = socket.set_read_timeout(Some(Duration::from_millis(500)));
    std::thread::spawn(move || {
        let mut buf = [0u8; 64];
        while !stop.load(Ordering::Relaxed) {
            if let Ok((n, from)) = socket.recv_from(&mut buf)
                && &buf[..n] == ASK
                && is_local(from.ip())
            {
                let _ = socket.send_to(&[ANSWER, &port.to_be_bytes()].concat(), from);
            }
        }
    });
}

fn find() -> Vec<SocketAddr> {
    let mut found = Vec::new();
    let Ok(socket) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else {
        return found;
    };
    let _ = socket.set_broadcast(true);
    let _ = socket.set_read_timeout(Some(Duration::from_millis(200)));
    let end = Instant::now() + Duration::from_millis(1500);
    let mut asked = None::<Instant>;
    let mut buf = [0u8; 64];
    while Instant::now() < end && found.len() < 8 {
        if asked.is_none_or(|t| t.elapsed() > Duration::from_millis(500)) {
            asked = Some(Instant::now());
            for to in [Ipv4Addr::BROADCAST, Ipv4Addr::LOCALHOST] {
                let _ = socket.send_to(ASK, (to, FIND_PORT));
            }
        }
        if let Ok((n, from)) = socket.recv_from(&mut buf)
            && let Some(&[a, b]) = buf[..n].strip_prefix(ANSWER)
        {
            let addr = SocketAddr::new(from.ip(), u16::from_be_bytes([a, b]));
            if !found.contains(&addr) {
                found.push(addr);
            }
        }
    }
    found
}

#[cfg(test)]
mod tests;
