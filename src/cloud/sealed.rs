//! End-to-end encryption: a layer around every service that encrypts notebooks and their names on
//! this computer before they are uploaded and decrypts them after they are downloaded.
//!
//! A random master key encrypts everything. The cloud folder holds one small key file in which the
//! master key is locked twice: with a key made from the user's password (Argon2id) and with one
//! made from a recovery code. Neither the password, the code nor the master key is ever uploaded.
//! On this computer the master key lies in the credential vault.
//!
//! What the service can still see: how many files there are, how large they are, and when they change.
//!
//! A folder with a key file is encrypted for everyone who uses it, and a computer that has
//! encryption on never uploads anything readable, not even when the key file has disappeared.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::{Arc, Mutex};

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use zeroize::{Zeroize as _, Zeroizing};

use super::manager::Kind;
use super::provider::{CloudProvider, RemoteFile};
use super::{CloudError, Result};

/// The key file. The services only list files that end like a notebook.
const KEY_FILE: &str = "NoteTypeSys encryption key.notes";
const MAGIC: &[u8; 4] = b"NSE1";
const NONCE: usize = 24;
const TAG: usize = 16;
/// Longest name, in bytes, that still fits a file name once it is encrypted.
const NAME_MAX: usize = 100;
pub const MIN_PASSWORD: usize = 10;

pub type Master = Zeroizing<[u8; 32]>;

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut b = [0u8; N];
    getrandom::getrandom(&mut b)
        .map_err(|_| CloudError::Data("Windows gave no random numbers for a key".into()))?;
    Ok(b)
}

/// HMAC-SHA-256.
fn mac(key: &[u8; 32], msg: &[u8]) -> [u8; 32] {
    let pad = |x: u8| {
        let mut p = Zeroizing::new([x; 64]);
        for (p, k) in p.iter_mut().zip(key) {
            *p ^= k;
        }
        p
    };
    let inner = Sha256::new()
        .chain_update(pad(0x36).as_slice())
        .chain_update(msg)
        .finalize();
    Sha256::new()
        .chain_update(pad(0x5c).as_slice())
        .chain_update(inner)
        .finalize()
        .into()
}

/// One key per purpose.
fn sub(master: &Master, what: &str) -> Master {
    Zeroizing::new(mac(master, what.as_bytes()))
}

fn encrypt(key: &Master, nonce: &[u8; NONCE], msg: &[u8], aad: &[u8]) -> Result<Vec<u8>> {
    XChaCha20Poly1305::new(Key::from_slice(key.as_slice()))
        .encrypt(XNonce::from_slice(nonce), Payload { msg, aad })
        .map_err(|_| CloudError::Data("encryption failed".into()))
}

fn decrypt(key: &Master, nonce: &[u8], msg: &[u8], aad: &[u8]) -> Option<Vec<u8>> {
    XChaCha20Poly1305::new(Key::from_slice(key.as_slice()))
        .decrypt(XNonce::from_slice(nonce), Payload { msg, aad })
        .ok()
}

// ---- text forms ------------------------------------------------------------------------------

const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";

/// Lower-case letters and digits without the ones that look alike; safe on every file system.
fn letters(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 8 / 5 + 1);
    let (mut acc, mut bits) = (0u32, 0);
    for b in bytes {
        acc = (acc << 8) | u32::from(*b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(LETTERS[(acc >> bits) as usize & 31] as char);
        }
        acc &= (1 << bits) - 1;
    }
    if bits > 0 {
        out.push(LETTERS[(acc << (5 - bits)) as usize & 31] as char);
    }
    out
}

fn from_letters(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 5 / 8);
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.bytes() {
        let v = LETTERS.iter().position(|l| *l == c)? as u32;
        acc = (acc << 5) | v;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    (acc == 0).then_some(out)
}

/// A name that is short enough to be encrypted. The end stays, because it tells notebooks apart.
pub fn short_name(name: &str) -> String {
    if name.len() <= NAME_MAX {
        return name.to_owned();
    }
    let mut head = 55;
    while !name.is_char_boundary(head) {
        head -= 1;
    }
    let mut tail = name.len() - 42;
    while !name.is_char_boundary(tail) {
        tail += 1;
    }
    format!("{}\u{2026}{}", &name[..head], &name[tail..])
}

fn seal_name(master: &Master, name: &str) -> Result<String> {
    let name = short_name(name);
    // The same name always gives the same text, so that a file is found again.
    let full = mac(&sub(master, "name nonce"), name.as_bytes());
    let mut nonce = [0u8; NONCE];
    nonce.copy_from_slice(&full[..NONCE]);
    let mut bytes = nonce.to_vec();
    bytes.extend(encrypt(&sub(master, "name"), &nonce, name.as_bytes(), b"")?);
    Ok(format!("{}.notesysnote", letters(&bytes)))
}

fn open_name(master: &Master, name: &str) -> Option<String> {
    let bytes = from_letters(name.strip_suffix(".notesysnote")?)?;
    if bytes.len() < NONCE + TAG {
        return None;
    }
    let plain = decrypt(&sub(master, "name"), &bytes[..NONCE], &bytes[NONCE..], b"")?;
    String::from_utf8(plain).ok()
}

fn seal_file(master: &Master, name: &str, data: &[u8]) -> Result<Vec<u8>> {
    let nonce = random()?;
    let body = encrypt(
        &sub(master, "file"),
        &nonce,
        data,
        short_name(name).as_bytes(),
    )?;
    let mut out = Vec::with_capacity(MAGIC.len() + NONCE + body.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&nonce);
    out.extend(body);
    Ok(out)
}

fn changed(name: &str) -> CloudError {
    CloudError::Data(format!(
        "the encrypted copy of \u{201c}{name}\u{201d} is damaged or was changed by someone else"
    ))
}

fn open_file(master: &Master, name: &str, data: &[u8]) -> Result<Vec<u8>> {
    let damaged = || changed(name);
    let rest = data
        .strip_prefix(MAGIC)
        .filter(|r| r.len() >= NONCE + TAG)
        .ok_or_else(damaged)?;
    let (nonce, body) = rest.split_at(NONCE);
    decrypt(&sub(master, "file"), nonce, body, name.as_bytes()).ok_or_else(damaged)
}

// ---- the key file ------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Lock {
    salt: String,
    nonce: String,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyFile {
    about: String,
    pub id: String,
    /// Counts the changes of the password, so that the newest key file wins.
    version: u32,
    memory_kib: u32,
    passes: u32,
    password: Lock,
    recovery: Lock,
}

const MEMORY_KIB: u32 = 64 * 1024;
const PASSES: u32 = 3;

fn password_key(password: &str, salt: &[u8], memory: u32, passes: u32) -> Result<Master> {
    // A key file that asks for absurd amounts must not freeze the computer.
    let params = (memory <= 1024 * 1024 && passes <= 16)
        .then(|| Params::new(memory, passes, 1, Some(32)).ok())
        .flatten()
        .ok_or_else(|| CloudError::Data("the key file is damaged".into()))?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, key.as_mut_slice())
        .map_err(|e| CloudError::Data(e.to_string()))?;
    Ok(key)
}

/// The recovery code has 160 random bits, so one hash is enough.
fn recovery_key(code: &str, salt: &[u8]) -> Option<Master> {
    let clean: String = code
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase();
    let mut raw = from_letters(&clean).filter(|r| r.len() == 20)?;
    let key = Sha256::new()
        .chain_update(b"NoteTypeSys recovery")
        .chain_update(salt)
        .chain_update(&raw)
        .finalize();
    raw.zeroize();
    Some(Zeroizing::new(key.into()))
}

fn lock(key: &Master, salt: &[u8], master: &Master, id: &str) -> Result<Lock> {
    let nonce = random()?;
    Ok(Lock {
        salt: letters(salt),
        nonce: letters(&nonce),
        key: letters(&encrypt(key, &nonce, master.as_slice(), id.as_bytes())?),
    })
}

impl Lock {
    fn open(&self, key: &Master, id: &str) -> Option<Master> {
        let nonce = from_letters(&self.nonce).filter(|n| n.len() == NONCE)?;
        let mut plain = decrypt(key, &nonce, &from_letters(&self.key)?, id.as_bytes())?;
        let master = <[u8; 32]>::try_from(plain.as_slice()).ok();
        plain.zeroize();
        master.map(Zeroizing::new)
    }
}

/// `abcd-efgh-…`, eight groups of four.
fn groups(code: &str) -> String {
    code.as_bytes()
        .chunks(4)
        .map(String::from_utf8_lossy)
        .collect::<Vec<_>>()
        .join("-")
}

impl KeyFile {
    /// A new master key, locked with `password`, and the recovery code.
    pub fn create(password: &str) -> Result<(Self, Master, String)> {
        let master: Master = Zeroizing::new(random()?);
        let id = letters(&random::<8>()?);
        let code = groups(&letters(&random::<20>()?));
        let salt: [u8; 16] = random()?;
        let recovery = recovery_key(&code, &salt)
            .ok_or_else(|| CloudError::Data("could not make a recovery code".into()))?;
        let file = Self {
            about:
                "This folder is encrypted by NoteTypeSys. Without this file nobody can read it, \
                    not even with the password. Do not delete it."
                    .into(),
            version: 1,
            memory_kib: MEMORY_KIB,
            passes: PASSES,
            password: Self::with_password(password, &master, &id)?,
            recovery: lock(&recovery, &salt, &master, &id)?,
            id,
        };
        Ok((file, master, code))
    }

    fn with_password(password: &str, master: &Master, id: &str) -> Result<Lock> {
        let salt: [u8; 16] = random()?;
        let key = password_key(password, &salt, MEMORY_KIB, PASSES)?;
        lock(&key, &salt, master, id)
    }

    pub fn change_password(&mut self, password: &str, master: &Master) -> Result<()> {
        self.password = Self::with_password(password, master, &self.id)?;
        self.memory_kib = MEMORY_KIB;
        self.passes = PASSES;
        self.version += 1;
        Ok(())
    }

    /// Open it with the password or the recovery code.
    pub fn open(&self, secret: &str) -> Result<Master> {
        let damaged = || CloudError::Data("the key file is damaged".into());
        let salt = from_letters(&self.recovery.salt).ok_or_else(damaged)?;
        if let Some(m) = recovery_key(secret, &salt).and_then(|k| self.recovery.open(&k, &self.id))
        {
            return Ok(m);
        }
        let salt = from_letters(&self.password.salt).ok_or_else(damaged)?;
        let key = password_key(secret, &salt, self.memory_kib, self.passes)?;
        self.password
            .open(&key, &self.id)
            .ok_or_else(|| CloudError::Auth("that password does not fit".into()))
    }

    fn read(bytes: &[u8]) -> Result<Self> {
        serde_json::from_slice(bytes)
            .map_err(|_| CloudError::Data("the key file is damaged".into()))
    }

    fn bytes(&self) -> Result<Vec<u8>> {
        serde_json::to_vec_pretty(self).map_err(|e| CloudError::Data(e.to_string()))
    }
}

// ---- the keys of this computer -------------------------------------------------------------------

/// The keys this computer has. Kept in the credential vault.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Ring {
    keys: BTreeMap<String, (String, KeyFile)>,
    /// The key that new cloud folders get. None: encryption is off.
    active: Option<String>,
    /// Services whose copies are to be made readable again.
    opening: BTreeSet<String>,
    /// Services where everything has been seen encrypted. A readable file there is not from us.
    #[serde(default)]
    sealed: BTreeSet<String>,
}

impl Ring {
    pub fn is_on(&self) -> bool {
        self.active.is_some()
    }

    fn master(&self, id: &str) -> Option<(Master, &KeyFile)> {
        let (text, file) = self.keys.get(id)?;
        let mut raw = from_letters(text)?;
        let master = <[u8; 32]>::try_from(raw.as_slice()).ok();
        raw.zeroize();
        Some((Zeroizing::new(master?), file))
    }

    pub fn add(&mut self, file: KeyFile, master: &Master) {
        self.active = Some(file.id.clone());
        self.opening.clear();
        self.sealed.clear();
        let text = letters(master.as_slice());
        self.keys.insert(file.id.clone(), (text, file));
    }

    /// Off: what these services hold is made readable again.
    pub fn turn_off(&mut self, services: impl Iterator<Item = String>) {
        self.active = None;
        self.opening = services.collect();
        self.sealed.clear();
    }

    pub fn change_password(&mut self, password: &str) -> Result<()> {
        let id = self.active.clone().unwrap_or_default();
        let (master, file) = self
            .master(&id)
            .ok_or_else(|| CloudError::Data("encryption is off".into()))?;
        let mut file = file.clone();
        file.change_password(password, &master)?;
        self.add(file, &master);
        Ok(())
    }
}

/// The keys, shared between the settings page and the threads that sync.
#[derive(Clone)]
pub struct Keys {
    pub ring: Arc<Mutex<Ring>>,
    /// Services that hold an encrypted folder this computer has no key for.
    pub locked: Arc<Mutex<BTreeSet<Kind>>>,
    pub save: Arc<dyn Fn(&Ring) + Send + Sync>,
}

impl Keys {
    pub fn update<T>(&self, change: impl FnOnce(&mut Ring) -> T) -> T {
        let mut ring = self.ring.lock().unwrap_or_else(|e| e.into_inner());
        let out = change(&mut ring);
        (self.save)(&ring);
        out
    }

    fn ring(&self) -> Ring {
        self.ring.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

// ---- the layer -------------------------------------------------------------------------------------

/// How the folder of a service is to be treated.
#[derive(Clone)]
enum State {
    Readable,
    /// Encrypted with this key.
    Sealed(Master),
    /// Encrypted so far; new versions are uploaded readable.
    Opening(Master),
}

pub struct Sealed {
    inner: Arc<dyn CloudProvider>,
    kind: Kind,
    keys: Keys,
    state: Mutex<Option<State>>,
    /// Files that are not in the form they should have.
    wrong: Mutex<HashSet<String>>,
}

impl Sealed {
    pub fn new(inner: Arc<dyn CloudProvider>, kind: Kind, keys: Keys) -> Self {
        Self {
            inner,
            kind,
            keys,
            state: Mutex::new(None),
            wrong: Mutex::new(HashSet::new()),
        }
    }

    fn key_file(files: &[RemoteFile]) -> Option<&RemoteFile> {
        files.iter().find(|f| f.name == KEY_FILE)
    }

    /// The key file of the service, to unlock it.
    pub fn read_key_file(inner: &dyn CloudProvider) -> Result<KeyFile> {
        let files = inner.list()?;
        let file = Self::key_file(&files)
            .ok_or_else(|| CloudError::Data("this folder is not encrypted".into()))?;
        KeyFile::read(&inner.download(file)?)
    }

    fn state(&self, files: &[RemoteFile]) -> Result<State> {
        if let Some(s) = self.state.lock().ok().and_then(|s| s.clone()) {
            return Ok(s);
        }
        let ring = self.keys.ring();
        let state = match Self::key_file(files) {
            Some(f) => {
                let there = KeyFile::read(&self.inner.download(f)?)?;
                let Some((master, here)) = ring.master(&there.id) else {
                    if let Ok(mut l) = self.keys.locked.lock() {
                        l.insert(self.kind);
                    }
                    return Err(CloudError::Auth(format!(
                        "what is in {} is encrypted. Enter its password in Settings, Sync & Backup",
                        self.kind.name()
                    )));
                };
                if here.version > there.version {
                    self.inner.upload(KEY_FILE, &here.bytes()?, Some(f))?;
                } else if here.version < there.version {
                    let active = ring.active.clone();
                    self.keys.update(|r| {
                        r.keys
                            .insert(there.id.clone(), (letters(master.as_slice()), there));
                        r.active = active;
                    });
                }
                if ring.opening.contains(self.kind.id()) {
                    State::Opening(master)
                } else {
                    State::Sealed(master)
                }
            }
            None => match ring.active.as_deref().and_then(|id| ring.master(id)) {
                Some((master, file)) => {
                    self.inner.upload(KEY_FILE, &file.bytes()?, None)?;
                    State::Sealed(master)
                }
                None => State::Readable,
            },
        };
        if let Ok(mut l) = self.keys.locked.lock() {
            l.remove(&self.kind);
        }
        if let Ok(mut s) = self.state.lock() {
            *s = Some(state.clone());
        }
        Ok(state)
    }

    fn current(&self) -> Result<State> {
        if let Some(s) = self.state.lock().ok().and_then(|s| s.clone()) {
            return Ok(s);
        }
        self.state(&self.inner.list()?)
    }

    /// The file as the service knows it.
    fn outer(&self, file: &RemoteFile, state: &State) -> Result<RemoteFile> {
        let is_open = match state {
            State::Readable => true,
            State::Sealed(_) => self.is_wrong(&file.id),
            State::Opening(_) => !self.is_wrong(&file.id),
        };
        let name = match state {
            State::Sealed(m) | State::Opening(m) if !is_open => seal_name(m, &file.name)?,
            _ => file.name.clone(),
        };
        Ok(RemoteFile {
            name,
            ..file.clone()
        })
    }

    fn is_wrong(&self, id: &str) -> bool {
        self.wrong.lock().is_ok_and(|w| w.contains(id))
    }

    /// Put `data` beside the file `old`, which has the other form, and remove that one.
    fn replace(&self, name: &str, data: &[u8], old: &RemoteFile) -> Result<RemoteFile> {
        let now = self.inner.list()?;
        let there = now.iter().find(|f| f.id == old.id);
        let Some(there) = there.filter(|f| f.rev == old.rev) else {
            return Err(CloudError::Conflict);
        };
        // An earlier try may have got this far.
        let half = now.iter().find(|f| f.name == name);
        let new = self.inner.upload(name, data, half)?;
        self.inner.remove_replaced(there)?;
        Ok(new)
    }
}

impl CloudProvider for Sealed {
    fn id(&self) -> &'static str {
        self.inner.id()
    }

    fn list(&self) -> Result<Vec<RemoteFile>> {
        let files = self.inner.list()?;
        let state = self.state(&files)?;
        let mut wrong = HashSet::new();
        let mut out: Vec<RemoteFile> = Vec::with_capacity(files.len());
        for f in files.iter().filter(|f| f.name != KEY_FILE) {
            let name = match &state {
                State::Readable => None,
                State::Sealed(m) | State::Opening(m) => open_name(m, &f.name),
            };
            let sealed = name.is_some();
            if sealed != matches!(state, State::Sealed(_)) && !matches!(state, State::Readable) {
                wrong.insert(f.id.clone());
            }
            let file = RemoteFile {
                name: name.unwrap_or_else(|| f.name.clone()),
                ..f.clone()
            };
            // Of two copies, the one in the form that is wanted goes first.
            if wrong.contains(&f.id) {
                out.push(file);
            } else {
                out.insert(0, file);
            }
        }
        if let State::Opening(_) = state
            && wrong.is_empty()
            && let Some(key) = Self::key_file(&files)
        {
            // Everything is readable again, so the key is not needed any more.
            self.inner.trash(key)?;
            self.keys.update(|r| r.opening.remove(self.kind.id()));
            if let Ok(mut s) = self.state.lock() {
                *s = Some(State::Readable);
            }
        }
        let service = self.kind.id();
        if matches!(state, State::Sealed(_))
            && wrong.is_empty()
            && !self.keys.ring().sealed.contains(service)
        {
            self.keys.update(|r| r.sealed.insert(service.to_owned()));
        }
        if let Ok(mut w) = self.wrong.lock() {
            *w = wrong;
        }
        Ok(out)
    }

    fn download(&self, file: &RemoteFile) -> Result<Vec<u8>> {
        let state = self.current()?;
        let outer = self.outer(file, &state)?;
        let bytes = self.inner.download(&outer)?;
        match &state {
            State::Sealed(m) | State::Opening(m) if outer.name != file.name => {
                open_file(m, &file.name, &bytes)
            }
            State::Sealed(_) if self.keys.ring().sealed.contains(self.kind.id()) => {
                Err(changed(&file.name))
            }
            _ => Ok(bytes),
        }
    }

    fn upload(&self, name: &str, data: &[u8], existing: Option<&RemoteFile>) -> Result<RemoteFile> {
        let state = self.current()?;
        let (to, bytes, shown) = match &state {
            State::Sealed(m) => (
                seal_name(m, name)?,
                seal_file(m, name, data)?,
                short_name(name),
            ),
            State::Readable | State::Opening(_) => {
                (name.to_owned(), data.to_vec(), name.to_owned())
            }
        };
        let old = existing.map(|e| self.outer(e, &state)).transpose()?;
        let new = match &old {
            Some(o) if self.is_wrong(&o.id) => self.replace(&to, &bytes, o)?,
            o => self.inner.upload(&to, &bytes, o.as_ref())?,
        };
        Ok(RemoteFile { name: shown, ..new })
    }

    fn trash(&self, file: &RemoteFile) -> Result<()> {
        let state = self.current()?;
        self.inner.trash(&self.outer(file, &state)?)
    }

    fn share_link(&self, file: &RemoteFile) -> Result<String> {
        match self.current()? {
            State::Sealed(_) => Err(CloudError::Unsupported(
                "your cloud copies are encrypted, so nobody could read what the link leads to. \
                 Export the notebook and send the file instead"
                    .into(),
            )),
            state => self.inner.share_link(&self.outer(file, &state)?),
        }
    }

    fn wants_again(&self, file: &RemoteFile) -> bool {
        self.is_wrong(&file.id)
    }
}

#[cfg(test)]
mod tests {
    use super::super::provider::LocalFolder;
    use super::*;
    use std::path::Path;

    fn keys() -> Keys {
        Keys {
            ring: Arc::default(),
            locked: Arc::default(),
            save: Arc::new(|_| {}),
        }
    }

    fn at(dir: &Path, keys: &Keys) -> Sealed {
        let folder = LocalFolder::new(dir, "Test");
        Sealed::new(Arc::new(folder), Kind::Dropbox, keys.clone())
    }

    fn everything(dir: &Path) -> Vec<(String, Vec<u8>)> {
        let mut out = Vec::new();
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            if e.path().is_dir() {
                out.extend(everything(&e.path()));
            } else {
                let name = e.file_name().to_string_lossy().into_owned();
                out.push((name, std::fs::read(e.path()).unwrap()));
            }
        }
        out
    }

    fn holds(all: &[(String, Vec<u8>)], what: &str) -> bool {
        all.iter()
            .any(|(n, b)| n.contains(what) || b.windows(what.len()).any(|w| w == what.as_bytes()))
    }

    #[test]
    fn hmac_and_letters_are_right() {
        // RFC 4231, test case 2, with the short key padded as HMAC does it.
        let mut key = [0u8; 32];
        key[..4].copy_from_slice(b"Jefe");
        let m = mac(&key, b"what do ya want for nothing?");
        assert_eq!(m[..4], [0x5b, 0xdc, 0xc1, 0x46]);
        for n in 0..40u8 {
            let b: Vec<u8> = (0..n).map(|i| i.wrapping_mul(73) ^ n).collect();
            assert_eq!(from_letters(&letters(&b)).as_deref(), Some(&b[..]), "{n}");
        }
    }

    #[test]
    fn a_readable_file_does_not_replace_an_encrypted_one() {
        let dir = tempfile::tempdir().unwrap();
        let keys = keys();
        let (file, master, _) = KeyFile::create("correct horse").unwrap();
        keys.update(|r| r.add(file, &master));
        let cloud = at(dir.path(), &keys);
        cloud.upload("Diary.notes", b"dear diary", None).unwrap();
        cloud.list().unwrap();
        LocalFolder::new(dir.path(), "Test")
            .upload("Diary.notes", b"forged", None)
            .unwrap();
        // Also after the next start.
        for cloud in [cloud, at(dir.path(), &keys)] {
            let files = cloud.list().unwrap();
            let got: Vec<_> = files.iter().map(|f| cloud.download(f).ok()).collect();
            assert!(got.contains(&Some(b"dear diary".to_vec())) && got.contains(&None));
            assert!(!got.contains(&Some(b"forged".to_vec())));
        }
    }

    #[test]
    fn a_folder_turns_unreadable_and_back() {
        let dir = tempfile::tempdir().unwrap();
        let keys = keys();
        let plain = at(dir.path(), &keys);
        plain
            .upload("Secret plan.notes", b"the plan", None)
            .unwrap();

        let (file, master, code) = KeyFile::create("correct horse").unwrap();
        keys.update(|r| r.add(file, &master));
        let cloud = at(dir.path(), &keys);
        let old = cloud.list().unwrap();
        assert_eq!(old[0].name, "Secret plan.notes");
        assert!(cloud.wants_again(&old[0]));
        assert_eq!(cloud.download(&old[0]).unwrap(), b"the plan");
        let up = cloud.upload("Secret plan.notes", b"the plan", Some(&old[0]));
        assert_eq!(up.unwrap().name, "Secret plan.notes");
        cloud.upload("Diary.notes", b"dear diary", None).unwrap();
        let all = everything(dir.path());
        for word in [
            "Secret",
            "the plan",
            "Diary",
            "dear",
            "correct horse",
            &code,
        ] {
            assert!(!holds(&all, word), "{word} can be read");
        }
        let files = at(dir.path(), &keys).list().unwrap();
        assert_eq!(files.len(), 2);
        let f = files.iter().find(|f| f.name == "Diary.notes").unwrap();
        assert!(!cloud.wants_again(f));
        assert_eq!(at(dir.path(), &keys).download(f).unwrap(), b"dear diary");
        assert!(at(dir.path(), &keys).share_link(f).is_err());

        // Another computer sees nothing until it has the password or the code.
        let other = super::tests::keys();
        assert!(matches!(
            at(dir.path(), &other).list(),
            Err(CloudError::Auth(_))
        ));
        assert!(
            at(dir.path(), &other)
                .upload("x.notes", b"x", None)
                .is_err()
        );
        assert!(other.locked.lock().unwrap().contains(&Kind::Dropbox));
        let folder = LocalFolder::new(dir.path(), "Test");
        let found = Sealed::read_key_file(&folder).unwrap();
        assert!(found.open("wrong horse").is_err());
        assert_eq!(found.open("correct horse").unwrap(), master);
        assert_eq!(found.open(&code.to_uppercase()).unwrap(), master);
        other.update(|r| r.add(found, &master));
        assert_eq!(at(dir.path(), &other).list().unwrap().len(), 2);
        assert!(other.locked.lock().unwrap().is_empty());

        // A new password reaches the folder and the other computer; the old one is worthless.
        keys.update(|r| r.change_password("battery staple"))
            .unwrap();
        at(dir.path(), &keys).list().unwrap();
        let found = Sealed::read_key_file(&folder).unwrap();
        assert!(found.open("correct horse").is_err());
        assert!(found.open("battery staple").is_ok() && found.open(&code).is_ok());
        at(dir.path(), &other).list().unwrap();
        assert_eq!(other.ring().keys, keys.ring().keys);

        // A lost key file is no reason to upload something readable.
        folder
            .trash(Sealed::key_file(&folder.list().unwrap()).unwrap())
            .unwrap();
        at(dir.path(), &keys)
            .upload("New.notes", b"new words", None)
            .unwrap();
        assert!(!holds(&everything(dir.path()), "new words"));

        // Off again.
        keys.update(|r| r.turn_off([Kind::Dropbox.id().to_owned()].into_iter()));
        let cloud = at(dir.path(), &keys);
        for f in cloud.list().unwrap() {
            assert!(cloud.wants_again(&f));
            let b = cloud.download(&f).unwrap();
            cloud.upload(&f.name, &b, Some(&f)).unwrap();
        }
        assert_eq!(cloud.list().unwrap().len(), 3);
        let names: Vec<String> = folder.list().unwrap().into_iter().map(|f| f.name).collect();
        assert!(names.iter().all(|n| n.len() < 20), "{names:?}");
        assert!(holds(&everything(dir.path()), "dear diary"));
    }

    #[test]
    fn a_changed_or_swapped_file_is_refused() {
        let (_, m, _) = KeyFile::create("0123456789").unwrap();
        let mut f = seal_file(&m, "a.notes", b"words").unwrap();
        assert_eq!(open_file(&m, "a.notes", &f).unwrap(), b"words");
        assert!(open_file(&m, "b.notes", &f).is_err());
        let last = f.len() - 1;
        f[last] ^= 1;
        assert!(open_file(&m, "a.notes", &f).is_err());
        assert!(open_file(&m, "a.notes", b"NSE1").is_err());
    }

    #[test]
    fn long_names_still_fit_a_file_name() {
        let (_, m, _) = KeyFile::create("0123456789").unwrap();
        let long = format!("{} (0a1b2c3d).notesysnote", "\u{65e5}\u{672c}".repeat(40));
        let sealed = seal_name(&m, &long).unwrap();
        assert!(sealed.len() < 250, "{}", sealed.len());
        let back = open_name(&m, &sealed).unwrap();
        assert!(back.ends_with("(0a1b2c3d).notesysnote") && back == short_name(&long));
    }
}
