//! The part of the cloud code the app talks to: knows which services are connected, runs sign-ins
//! and syncs on background threads, and reports back through a channel the UI polls.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use uuid::Uuid;
use zeroize::Zeroizing;

use super::http::{HttpClient, default_client};
use super::localindex::LocalIndex;
use super::merge::Conflict;
use super::oauth::{self, OAuthApp, Session};
use super::provider::{
    CloudConfig, CloudProvider, GoogleDrive, LocalFolder, OneDrive, RemoteFile, WebDav,
    icloud_drive_dir,
};
use super::sealed::{KeyFile, Keys, Ring, Sealed};
use super::services::{Service, Where};
use super::sync::{Action, Outcome, SyncStore, sync_notebook};
use super::vault::Vault;
use super::{CloudError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Google,
    OneDrive,
    WebDav,
    /// The iCloud Drive folder on this computer.
    ICloud,
    /// iCloud through CloudKit JS and the browser page.
    CloudKit,
    /// The desktop apps of these services keep a folder in sync; NoteTypeSys saves into `<folder>\NoteTypeSys`.
    GoogleFolder,
    OneDriveFolder,
    Dropbox,
    ProtonDrive,
}

impl Kind {
    pub const ALL: [Kind; 9] = [
        Kind::Google,
        Kind::OneDrive,
        Kind::CloudKit,
        Kind::ICloud,
        Kind::WebDav,
        Kind::GoogleFolder,
        Kind::OneDriveFolder,
        Kind::Dropbox,
        Kind::ProtonDrive,
    ];

    pub fn for_service(s: Service) -> Option<Kind> {
        match s {
            Service::ICloud => Some(Kind::ICloud),
            other => Kind::ALL
                .into_iter()
                .find(|k| k.desktop_service() == Some(other)),
        }
    }

    /// The service whose desktop app's folder this kind uses (not iCloud Drive: that one has its own settings).
    pub fn desktop_service(self) -> Option<Service> {
        match self {
            Kind::GoogleFolder => Some(Service::GoogleDrive),
            Kind::OneDriveFolder => Some(Service::OneDrive),
            Kind::Dropbox => Some(Service::Dropbox),
            Kind::ProtonDrive => Some(Service::ProtonDrive),
            _ => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Kind::Google => "google",
            Kind::OneDrive => "onedrive",
            Kind::WebDav => "webdav",
            Kind::ICloud => "folder",
            Kind::CloudKit => "icloud",
            Kind::GoogleFolder => "google-folder",
            Kind::OneDriveFolder => "onedrive-folder",
            Kind::Dropbox => "dropbox",
            Kind::ProtonDrive => "proton",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Kind::Google => "Google Drive",
            Kind::OneDrive => "OneDrive",
            Kind::WebDav => "WebDAV / document system",
            Kind::ICloud => "iCloud Drive",
            Kind::CloudKit => "iCloud",
            Kind::GoogleFolder => "Google Drive (desktop app)",
            Kind::OneDriveFolder => "OneDrive (desktop app)",
            Kind::Dropbox => "Dropbox",
            Kind::ProtonDrive => "Proton Drive",
        }
    }
}

/// A notebook to sync: its id, its title and its `.notes` file.
#[derive(Debug, Clone)]
pub struct Item {
    pub id: Uuid,
    pub title: String,
    pub path: PathBuf,
}

#[derive(Debug)]
pub enum Event {
    Connected(Kind, std::result::Result<(), String>),
    Synced {
        kind: Kind,
        item: Item,
        result: std::result::Result<Outcome, String>,
    },
    SyncAllDone {
        kind: Kind,
        ok: usize,
        failed: usize,
    },
    Link {
        title: String,
        result: std::result::Result<String, String>,
    },
    Listed(Kind, std::result::Result<Vec<RemoteFile>, String>),
    Downloaded {
        name: String,
        result: std::result::Result<PathBuf, String>,
    },
    /// The browser has to be opened at this address to sign in.
    OpenBrowser(String),
    /// Encryption is on; here is the recovery code. Or it did not work.
    Encrypted(std::result::Result<String, String>),
    PasswordChanged,
    Unlocked(Kind),
}

/// Service addresses; only tests point them elsewhere.
#[derive(Debug, Clone, Default)]
pub struct Endpoints {
    pub google_token: Option<String>,
    pub drive_base: Option<String>,
}

pub struct CloudManager {
    pub endpoints: Endpoints,
    /// Registrations shipped with the program (see `assets/cloud/clients.json`).
    bundled: CloudConfig,
    dir: PathBuf,
    http: Arc<dyn HttpClient>,
    vault: Option<Arc<Mutex<Vault>>>,
    pub vault_error: Option<String>,
    pub config: CloudConfig,
    sessions: std::collections::HashMap<Kind, Arc<Session>>,
    /// The CloudKit page's listener, once iCloud has been connected this run.
    bridge: Option<Arc<super::cloudkit::Bridge>>,
    store: Arc<Mutex<SyncStore>>,
    keys: Keys,
    tx: Sender<Event>,
    pub rx: Receiver<Event>,
    pub busy: BTreeSet<String>,
    /// What happened lately, newest last (shown on the Cloud page).
    pub log: Vec<String>,
    pub local: LocalIndex,
    /// Where the desktop apps' folders are looked for (tests point it at a temporary folder).
    pub places: Where,
}

/// Where the keys for encrypted folders lie in the vault.
const RING: &str = "e2ee/ring";

fn clean_name(title: &str) -> String {
    let t: String = title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '(' | ')') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let t = t.trim().trim_matches('.').to_string();
    if t.is_empty() {
        "Notebook".into()
    } else {
        t.chars().take(80).collect()
    }
}

/// The name a notebook has in the cloud: the one it was first uploaded under, or a new one.
fn cloud_name(store: &SyncStore, kind: Kind, item: &Item, encrypted: bool) -> String {
    if let Some(r) = store.record(kind.id(), item.id) {
        return r.remote_name.clone();
    }
    let id = &item.id.to_string()[..8];
    let name = format!("{} ({id}).notesysnote", clean_name(&item.title));
    if encrypted {
        super::sealed::short_name(&name)
    } else {
        name
    }
}

/// Sync one notebook; also gives its name in the cloud. Only for threads in the background: the
/// store is held for the whole transfer, so the window must never wait for it.
fn sync_item(
    store: &Mutex<SyncStore>,
    provider: &dyn CloudProvider,
    kind: Kind,
    item: &Item,
    encrypted: bool,
) -> Result<(String, Outcome)> {
    let mut s = store
        .lock()
        .map_err(|_| CloudError::Data("sync is busy".into()))?;
    let name = cloud_name(&s, kind, item, encrypted);
    let outcome = sync_notebook(provider, &mut s, item.id, &name, &item.path)?;
    Ok((name, outcome))
}

impl CloudManager {
    pub fn new(dir: &Path) -> CloudManager {
        Self::with_http(dir, default_client())
    }

    pub fn with_http(dir: &Path, http: Arc<dyn HttpClient>) -> CloudManager {
        let (tx, rx) = channel();
        let (vault, vault_error) = match Vault::open(dir) {
            Ok(v) => (Some(Arc::new(Mutex::new(v))), None),
            Err(e) => (None, Some(e.to_string())),
        };
        let mut config = CloudConfig::load(dir);
        let mut migrated = false;
        if let Some(v) = &vault
            && let Ok(mut guard) = v.lock()
        {
            if let Some(s) = config
                .google
                .client_secret
                .clone()
                .filter(|s| !s.is_empty())
            {
                let _ = guard.set("google/client_secret", &s);
                migrated = true;
            } else if let Some(s) = guard.get("google/client_secret") {
                config.google.client_secret = Some(s.to_string());
            }
            if !config.cloudkit.api_token.is_empty() {
                let _ = guard.set("cloudkit/api_token", &config.cloudkit.api_token);
                migrated = true;
            } else if let Some(t) = guard.get("cloudkit/api_token") {
                config.cloudkit.api_token = t.to_string();
            }
        }
        if migrated {
            let _ = config.save(dir);
        }
        let ring: Ring = vault
            .as_ref()
            .and_then(|v| {
                let text = Zeroizing::new(v.lock().ok()?.get(RING)?.to_owned());
                serde_json::from_str(&text).ok()
            })
            .unwrap_or_default();
        let safe = vault.clone();
        let keys = Keys {
            ring: Arc::new(Mutex::new(ring)),
            locked: Arc::default(),
            save: Arc::new(move |ring| {
                if let Some(v) = &safe
                    && let Ok(mut v) = v.lock()
                    && let Ok(text) = serde_json::to_string(ring).map(Zeroizing::new)
                {
                    let _ = v.set(RING, &text);
                }
            }),
        };
        let mut m = CloudManager {
            endpoints: Endpoints::default(),
            bundled: super::provider::bundled(),
            dir: dir.to_path_buf(),
            http,
            vault,
            vault_error,
            config,
            sessions: Default::default(),
            bridge: None,
            store: Arc::new(Mutex::new(SyncStore::open(dir))),
            keys,
            tx,
            rx,
            busy: BTreeSet::new(),
            log: Vec::new(),
            local: LocalIndex::load(dir),
            places: Where::real(),
        };
        m.rebuild_sessions();
        m
    }

    /// What is used: the user's own keys (Advanced) where given, else the ones shipped with NoteTypeSys.
    pub fn effective(&self) -> CloudConfig {
        self.config.with_defaults(&self.bundled)
    }

    /// Whether Connect can work for this service at all (it has an app registration).
    pub fn has_keys(&self, kind: Kind) -> bool {
        let e = self.effective();
        match kind {
            Kind::Google => !e.google.client_id.trim().is_empty(),
            Kind::OneDrive => !e.microsoft.client_id.trim().is_empty(),
            Kind::CloudKit => e.cloudkit.is_set(),
            Kind::ICloud | Kind::WebDav => true,
            Kind::GoogleFolder | Kind::OneDriveFolder | Kind::Dropbox | Kind::ProtonDrive => true,
        }
    }

    pub fn rebuild_sessions(&mut self) {
        self.sessions.clear();
        if let Some(v) = &self.vault {
            let mut g = oauth::google_spec();
            if let Some(t) = &self.endpoints.google_token {
                g.token_url = t.clone();
            }
            let e = self.effective();
            for (kind, spec, app) in [
                (Kind::Google, g, e.google.clone()),
                (Kind::OneDrive, oauth::microsoft_spec(), e.microsoft.clone()),
            ] {
                self.sessions.insert(
                    kind,
                    Arc::new(Session::new(spec, app, self.http.clone(), v.clone())),
                );
            }
        }
    }

    pub fn clear_vault(&mut self) {
        if let Some(v) = &self.vault
            && let Ok(mut guard) = v.lock()
        {
            let _ = guard.clear_all();
        }
        if let Ok(mut r) = self.keys.ring.lock() {
            *r = Ring::default();
        }
        self.rebuild_sessions();
    }

    pub fn save_config(&mut self) {
        if let Some(v) = &self.vault
            && let Ok(mut guard) = v.lock()
        {
            match self
                .config
                .google
                .client_secret
                .as_deref()
                .filter(|s| !s.is_empty())
            {
                Some(s) => {
                    let _ = guard.set("google/client_secret", s);
                }
                None => {
                    let _ = guard.remove("google/client_secret");
                }
            }
            if self.config.cloudkit.api_token.is_empty() {
                let _ = guard.remove("cloudkit/api_token");
            } else {
                let _ = guard.set("cloudkit/api_token", &self.config.cloudkit.api_token);
            }
        }
        let _ = self.config.save(&self.dir);
        self.rebuild_sessions();
    }

    pub fn save_local(&self) {
        let _ = self.local.save(&self.dir);
    }

    pub fn note(&mut self, line: impl Into<String>) {
        self.log.push(format!(
            "{}  {}",
            crate::i18n::Said::said(&chrono::Local::now(), "%H:%M"),
            line.into()
        ));
        if self.log.len() > 40 {
            self.log.remove(0);
        }
    }

    // ---- accounts

    pub fn is_connected(&self, kind: Kind) -> bool {
        match kind {
            Kind::Google | Kind::OneDrive => {
                self.sessions.get(&kind).is_some_and(|s| s.is_signed_in())
            }
            Kind::WebDav => {
                !self.config.webdav_url.is_empty()
                    && self
                        .vault
                        .as_ref()
                        .is_some_and(|v| v.lock().is_ok_and(|v| v.get("webdav/password").is_some()))
            }
            Kind::ICloud => {
                !self.effective().cloudkit.is_set()
                    && self.config.icloud_dir.as_ref().is_some_and(|d| d.is_dir())
            }
            Kind::CloudKit => {
                self.effective().cloudkit.is_set()
                    && self
                        .bridge
                        .as_ref()
                        .is_some_and(|b| b.is_alive() && b.user().is_some())
            }
            Kind::GoogleFolder | Kind::OneDriveFolder | Kind::Dropbox | Kind::ProtonDrive => {
                self.config.folder_services.iter().any(|s| s == kind.id())
                    && self.desktop_folder(kind).is_some()
            }
        }
    }

    pub fn any_connected(&self) -> bool {
        Kind::ALL.into_iter().any(|k| self.is_connected(k))
    }

    pub fn is_sync_busy(&self, kind: Kind) -> bool {
        let key = match kind {
            Kind::Google => "sync/google",
            Kind::OneDrive => "sync/onedrive",
            Kind::WebDav => "sync/webdav",
            Kind::ICloud => "sync/folder",
            Kind::CloudKit => "sync/icloud",
            Kind::GoogleFolder => "sync/google-folder",
            Kind::OneDriveFolder => "sync/onedrive-folder",
            Kind::Dropbox => "sync/dropbox",
            Kind::ProtonDrive => "sync/proton",
        };
        self.busy.contains(key)
    }

    /// The sync folder of a desktop app, if it is on this computer now.
    pub fn desktop_folder(&self, kind: Kind) -> Option<PathBuf> {
        kind.desktop_service()?.sync_folder(&self.places)
    }

    /// Turn on the services the user picked in Setup, once each one's folder exists (the app may need
    /// a sign-in first, so this is tried again on every call). Returns the services newly switched on.
    /// A service the user turned off again is not switched back on: it stays recorded as adopted.
    pub fn adopt_installer_choices(&mut self, local_data: &Path) -> Vec<Service> {
        let text = std::fs::read_to_string(local_data.join(super::services::CHOICES_FILE))
            .unwrap_or_default();
        let mut switched = Vec::new();
        for svc in super::services::choices_from_json(&text) {
            if self.config.adopted.iter().any(|a| a == svc.id()) {
                continue;
            }
            let Some(folder) = svc.sync_folder(&self.places) else {
                continue;
            };
            let _ = std::fs::create_dir_all(super::services::notesys_folder(&folder));
            match svc {
                Service::ICloud => self.config.icloud_dir = Some(folder),
                other => {
                    let kind = Kind::ALL
                        .into_iter()
                        .find(|k| k.desktop_service() == Some(other));
                    if let Some(k) = kind {
                        self.config.folder_services.push(k.id().to_string());
                    }
                }
            }
            self.config.adopted.push(svc.id().to_string());
            self.note(format!(
                "{} is on: notebooks are also saved to its NoteTypeSys folder",
                svc.name()
            ));
            switched.push(svc);
        }
        if !switched.is_empty() {
            self.save_config();
        }
        switched
    }

    /// Choices from Setup whose folder has not appeared yet (the app is installed but not signed in).
    pub fn waiting_for_signin(&self, local_data: &Path) -> Vec<Service> {
        let text = std::fs::read_to_string(local_data.join(super::services::CHOICES_FILE))
            .unwrap_or_default();
        super::services::choices_from_json(&text)
            .into_iter()
            .filter(|s| !self.config.adopted.iter().any(|a| a == s.id()))
            .collect()
    }

    pub fn icloud_suggestion(&self) -> Option<PathBuf> {
        icloud_drive_dir()
    }

    pub fn set_webdav_password(&mut self, password: &str) -> Result<()> {
        let v = self.vault.as_ref().ok_or_else(|| {
            CloudError::Auth(
                self.vault_error
                    .clone()
                    .unwrap_or_else(|| "the vault is not available".into()),
            )
        })?;
        v.lock()
            .map_err(|_| CloudError::Data("vault busy".into()))?
            .set("webdav/password", password)
    }

    pub fn disconnect(&mut self, kind: Kind) {
        match kind {
            Kind::Google | Kind::OneDrive => {
                if let Some(s) = self.sessions.get(&kind) {
                    let _ = s.sign_out();
                }
            }
            Kind::WebDav => {
                if let Some(v) = &self.vault
                    && let Ok(mut v) = v.lock()
                {
                    let _ = v.remove("webdav/password");
                }
            }
            Kind::ICloud => self.config.icloud_dir = None,
            Kind::GoogleFolder | Kind::OneDriveFolder | Kind::Dropbox | Kind::ProtonDrive => {
                self.config.folder_services.retain(|s| s != kind.id())
            }
            Kind::CloudKit => {
                if let Some(b) = self.bridge.take() {
                    b.close();
                }
            }
        }
        self.save_config();
        self.note(crate::i18n::fill("Disconnected from {}", &[&kind.name()]));
    }

    /// The service, with everything encrypted that goes there if the user wants it so.
    pub fn provider(&self, kind: Kind) -> Result<Arc<dyn CloudProvider>> {
        let inner = self.bare_provider(kind)?;
        Ok(Arc::new(Sealed::new(inner, kind, self.keys.clone())))
    }

    pub fn is_encrypted(&self) -> bool {
        self.keys.ring.lock().is_ok_and(|r| r.is_on())
    }

    /// Services whose folder is encrypted with a key that this computer does not have.
    pub fn locked(&self) -> Vec<Kind> {
        let connected = |k: &Kind| self.is_connected(*k);
        let all = self.keys.locked.lock();
        all.map(|l| l.iter().copied().filter(connected).collect())
            .unwrap_or_default()
    }

    fn vault_ready(&self) -> Result<()> {
        match (&self.vault, &self.vault_error) {
            (Some(_), _) => Ok(()),
            (None, e) => Err(CloudError::Data(
                e.clone()
                    .unwrap_or_else(|| "the vault is not available".into()),
            )),
        }
    }

    /// Encrypt what is in the cloud from now on. The recovery code comes back as an event.
    pub fn encrypt(&mut self, password: Zeroizing<String>) {
        self.crypt("encrypt", move |keys| {
            let (file, master, code) = KeyFile::create(&password)?;
            keys.update(|r| r.add(file, &master));
            Ok(Event::Encrypted(Ok(code)))
        });
    }

    pub fn change_password(&mut self, password: Zeroizing<String>) {
        self.crypt("encrypt", move |keys| {
            let mut ring = keys
                .ring
                .lock()
                .map_err(|_| CloudError::Data("the keys are busy".into()))?
                .clone();
            ring.change_password(&password)?;
            keys.update(|r| *r = ring);
            Ok(Event::PasswordChanged)
        });
    }

    /// Open the folder of a service with its password or recovery code.
    pub fn unlock(&mut self, kind: Kind, secret: Zeroizing<String>) {
        let inner = self.bare_provider(kind);
        self.crypt("encrypt", move |keys| {
            let file = Sealed::read_key_file(inner?.as_ref())?;
            let master = file.open(&secret)?;
            keys.update(|r| r.add(file, &master));
            if let Ok(mut l) = keys.locked.lock() {
                l.remove(&kind);
            }
            Ok(Event::Unlocked(kind))
        });
    }

    /// Make the copies in the connected services readable again.
    pub fn decrypt(&mut self) {
        let on = Kind::ALL.into_iter().filter(|k| self.is_connected(*k));
        let ids: Vec<String> = on.map(|k| k.id().to_owned()).collect();
        self.keys.update(|r| r.turn_off(ids.into_iter()));
        self.note("Encryption is off");
    }

    /// Work with keys takes a second on purpose, so it is not done on the thread of the window.
    fn crypt(&mut self, what: &str, work: impl FnOnce(&Keys) -> Result<Event> + Send + 'static) {
        let ready = self.vault_ready();
        if !self.busy.insert(what.to_owned()) {
            return;
        }
        let (tx, keys) = (self.tx.clone(), self.keys.clone());
        std::thread::spawn(move || {
            let done = ready.and_then(|()| work(&keys));
            let _ = tx.send(done.unwrap_or_else(|e| Event::Encrypted(Err(e.to_string()))));
        });
    }

    fn bare_provider(&self, kind: Kind) -> Result<Arc<dyn CloudProvider>> {
        match kind {
            Kind::Google | Kind::OneDrive => {
                let s = self.sessions.get(&kind).cloned().ok_or_else(|| {
                    CloudError::Auth(
                        self.vault_error
                            .clone()
                            .unwrap_or_else(|| "the vault is not available".into()),
                    )
                })?;
                if !s.is_signed_in() {
                    return Err(CloudError::Auth(format!(
                        "not connected to {}",
                        kind.name()
                    )));
                }
                Ok(if kind == Kind::Google {
                    match &self.endpoints.drive_base {
                        Some(b) => Arc::new(GoogleDrive::with_base(s, self.http.clone(), b)),
                        None => Arc::new(GoogleDrive::new(s, self.http.clone())),
                    }
                } else {
                    Arc::new(OneDrive::new(s, self.http.clone()))
                })
            }
            Kind::WebDav => {
                let pw = self
                    .vault
                    .as_ref()
                    .and_then(|v| {
                        v.lock()
                            .ok()
                            .and_then(|v| v.get("webdav/password").map(str::to_string))
                    })
                    .ok_or_else(|| CloudError::Auth("enter the password first".into()))?;
                Ok(Arc::new(WebDav::new(
                    self.http.clone(),
                    &self.config.webdav_url,
                    &self.config.webdav_email,
                    &pw,
                )))
            }
            Kind::CloudKit => {
                let b = self.bridge.clone().filter(|b| b.is_alive() && b.user().is_some()).ok_or_else(|| CloudError::Network("not connected to the browser: open the iCloud page from Settings > Cloud & Sync and sign in".into()))?;
                Ok(Arc::new(super::cloudkit::CloudKitProvider::new(b)))
            }
            Kind::GoogleFolder | Kind::OneDriveFolder | Kind::Dropbox | Kind::ProtonDrive => {
                let enabled = self.config.folder_services.iter().any(|s| s == kind.id());
                let d = self.desktop_folder(kind).filter(|_| enabled).ok_or_else(|| CloudError::Unsupported(format!("{} is not set up on this computer yet: install it, sign in, then connect", kind.name())))?;
                Ok(Arc::new(LocalFolder::new(&d, kind.name())))
            }
            Kind::ICloud => {
                let d = self
                    .config
                    .icloud_dir
                    .clone()
                    .filter(|d| d.is_dir())
                    .ok_or_else(|| {
                        CloudError::Unsupported("choose the iCloud Drive folder first".into())
                    })?;
                Ok(Arc::new(LocalFolder::new(&d, "iCloud Drive")))
            }
        }
    }

    /// Sign in. OAuth services open the browser; WebDAV checks the address and password.
    pub fn connect(&mut self, kind: Kind) {
        let key = format!("connect/{}", kind.id());
        if !self.busy.insert(key.clone()) {
            return;
        }
        let tx = self.tx.clone();
        match kind {
            Kind::Google | Kind::OneDrive => {
                if !self.has_keys(kind) {
                    self.busy.remove(&key);
                    let _ = tx.send(Event::Connected(kind, Err("this build of NoteTypeSys has no sign-in registration for the service yet. You can paste your own under Own keys, folders & tags (see docs/CLOUD_SETUP.md).".into())));
                    return;
                }
                let Some(session) = self.sessions.get(&kind).cloned() else {
                    self.busy.remove(&key);
                    let _ = tx.send(Event::Connected(
                        kind,
                        Err(self
                            .vault_error
                            .clone()
                            .unwrap_or_else(|| "the vault is not available".into())),
                    ));
                    return;
                };
                let http = self.http.clone();
                std::thread::spawn(move || {
                    let result = (|| -> Result<()> {
                        let attempt = oauth::begin_login(&session.spec, &session.app)?;
                        let _ = tx.send(Event::OpenBrowser(attempt.url.clone()));
                        let token = attempt.finish(http.as_ref(), Duration::from_secs(300))?;
                        session.store(token)
                    })();
                    let _ = tx.send(Event::Connected(kind, result.map_err(|e| e.to_string())));
                });
            }
            Kind::CloudKit => {
                if !self.effective().cloudkit.is_set() {
                    self.busy.remove(&key);
                    let _ = tx.send(Event::Connected(kind, Err("enter the CloudKit container and API token first (Settings > Cloud & Sync > iCloud)".into())));
                    return;
                }
                let bridge = match self.bridge.clone() {
                    Some(b) => b,
                    None => match super::cloudkit::Bridge::start(self.effective().cloudkit) {
                        Ok(b) => {
                            let b = Arc::new(b);
                            self.bridge = Some(b.clone());
                            b
                        }
                        Err(e) => {
                            self.busy.remove(&key);
                            let _ = tx.send(Event::Connected(kind, Err(e.to_string())));
                            return;
                        }
                    },
                };
                let url = bridge.page_url();
                std::thread::spawn(move || {
                    let _ = tx.send(Event::OpenBrowser(url));
                    // Wait for the page to sign in (5 minutes at most).
                    let start = std::time::Instant::now();
                    while start.elapsed() < Duration::from_secs(300) {
                        if bridge.is_alive() && bridge.user().is_some() {
                            let _ = tx.send(Event::Connected(kind, Ok(())));
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(250));
                    }
                    let _ = tx.send(Event::Connected(
                        kind,
                        Err("the iCloud sign-in page was not completed".into()),
                    ));
                });
            }
            Kind::GoogleFolder | Kind::OneDriveFolder | Kind::Dropbox | Kind::ProtonDrive => {
                if self.desktop_folder(kind).is_none() {
                    self.busy.remove(&key);
                    let _ = tx.send(Event::Connected(kind, Err(format!("{} was not found on this computer. Install it (Setup can do that with winget) and sign in to it, then click Connect again.", kind.name()))));
                    return;
                }
                if !self.config.folder_services.iter().any(|s| s == kind.id()) {
                    self.config.folder_services.push(kind.id().to_string());
                    self.save_config();
                }
                let p = self.provider(kind);
                std::thread::spawn(move || {
                    let result = p.and_then(|p| p.list().map(|_| ()));
                    let _ = tx.send(Event::Connected(kind, result.map_err(|e| e.to_string())));
                });
            }
            Kind::WebDav | Kind::ICloud => {
                // iCloud Drive without any setup: use the folder iCloud for Windows already keeps.
                if kind == Kind::ICloud && self.config.icloud_dir.is_none() {
                    match self.icloud_suggestion() {
                        Some(d) => {
                            self.config.icloud_dir = Some(d);
                            self.save_config();
                        }
                        None => {
                            self.busy.remove(&key);
                            let _ = tx.send(Event::Connected(kind, Err("iCloud Drive was not found on this computer. Install iCloud for Windows from the Microsoft Store and sign in there, then click Connect again.".into())));
                            return;
                        }
                    }
                }
                let p = self.provider(kind);
                std::thread::spawn(move || {
                    let result = p.and_then(|p| p.list().map(|_| ()));
                    let _ = tx.send(Event::Connected(kind, result.map_err(|e| e.to_string())));
                });
            }
        }
    }

    // ---- syncing

    #[cfg(test)]
    pub fn is_synced(&self, id: Uuid) -> bool {
        self.store.lock().is_ok_and(|s| s.is_synced(id))
    }

    /// Sync these notebooks in the background, one after another.
    pub fn sync(&mut self, kind: Kind, items: Vec<Item>) {
        let key = format!("sync/{}", kind.id());
        if items.is_empty() || !self.busy.insert(key) {
            return;
        }
        self.start(kind, items);
    }

    /// Sync notebooks that were just closed. It waits for a sync that is running already.
    pub fn sync_closed(&mut self, kind: Kind, items: Vec<Item>) {
        if !items.is_empty() {
            self.busy.insert(format!("sync/{}", kind.id()));
            self.start(kind, items);
        }
    }

    fn start(&mut self, kind: Kind, items: Vec<Item>) {
        let provider = match self.provider(kind) {
            Ok(p) => p,
            Err(e) => {
                self.busy.remove(&format!("sync/{}", kind.id()));
                self.note(format!("{}: {e}", kind.name()));
                return;
            }
        };
        let (store, encrypted, tx) = (self.store.clone(), self.is_encrypted(), self.tx.clone());
        let held = crate::model::places::hold();
        std::thread::spawn(move || {
            let _held = held;
            let (mut ok, mut failed) = (0, 0);
            for item in items {
                let result = sync_item(&store, provider.as_ref(), kind, &item, encrypted);
                if result.is_ok() {
                    ok += 1
                } else {
                    failed += 1
                }
                let _ = tx.send(Event::Synced {
                    kind,
                    item,
                    result: result.map(|(_, o)| o).map_err(|e| e.to_string()),
                });
            }
            let _ = tx.send(Event::SyncAllDone { kind, ok, failed });
        });
    }

    /// Sync and wait for it, but no longer than `timeout` (used when quitting NoteTypeSys).
    pub fn sync_and_wait(&mut self, kind: Kind, items: Vec<Item>, timeout: Duration) {
        if items.is_empty() {
            return;
        }
        let Ok(provider) = self.provider(kind) else {
            return;
        };
        let (store, encrypted) = (self.store.clone(), self.is_encrypted());
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let held = crate::model::places::hold();
        std::thread::spawn(move || {
            let _held = held;
            for item in items {
                let _ = sync_item(&store, provider.as_ref(), kind, &item, encrypted);
            }
            let _ = done_tx.send(());
        });
        let _ = done_rx.recv_timeout(timeout);
    }

    pub fn share_link(&mut self, kind: Kind, item: &Item) {
        let provider = match self.provider(kind) {
            Ok(p) => p,
            Err(e) => {
                let _ = self.tx.send(Event::Link {
                    title: item.title.clone(),
                    result: Err(e.to_string()),
                });
                return;
            }
        };
        let item = item.clone();
        let (store, encrypted) = (self.store.clone(), self.is_encrypted());
        let tx = self.tx.clone();
        let held = crate::model::places::hold();
        std::thread::spawn(move || {
            let _held = held;
            let result = (|| -> Result<String> {
                // A link needs the file to be in the cloud: sync it first.
                let (name, _) = sync_item(&store, provider.as_ref(), kind, &item, encrypted)?;
                let file = provider
                    .list()?
                    .into_iter()
                    .find(|f| f.name == name)
                    .ok_or_else(|| CloudError::Data("the file is not in the cloud".into()))?;
                provider.share_link(&file)
            })();
            let _ = tx.send(Event::Link {
                title: item.title,
                result: result.map_err(|e| e.to_string()),
            });
        });
    }

    /// What the cloud holds, for the "Get from cloud" list.
    pub fn list_remote(&mut self, kind: Kind) {
        let tx = self.tx.clone();
        match self.provider(kind) {
            Ok(p) => {
                std::thread::spawn(move || {
                    let _ = tx.send(Event::Listed(kind, p.list().map_err(|e| e.to_string())));
                });
            }
            Err(e) => {
                let _ = tx.send(Event::Listed(kind, Err(e.to_string())));
            }
        }
    }

    /// Fetch one cloud file into `into` (a new local `.notes` file), for importing.
    pub fn download(&mut self, kind: Kind, file: RemoteFile, into: PathBuf) {
        let tx = self.tx.clone();
        let name = file.name.clone();
        match self.provider(kind) {
            Ok(p) => {
                std::thread::spawn(move || {
                    let r = p.download(&file).and_then(|b| {
                        std::fs::write(&into, b)
                            .map_err(|e| CloudError::Data(e.to_string()))
                            .map(|_| into)
                    });
                    let _ = tx.send(Event::Downloaded {
                        name,
                        result: r.map_err(|e| e.to_string()),
                    });
                });
            }
            Err(e) => {
                let _ = tx.send(Event::Downloaded {
                    name,
                    result: Err(e.to_string()),
                });
            }
        }
    }

    /// Move a notebook's cloud copy to the service's own trash (when the notebook is deleted for good).
    pub fn trash_remote(&mut self, id: Uuid) {
        let providers: Vec<_> = Kind::ALL
            .into_iter()
            .filter_map(|k| Some((k, self.provider(k).ok()?)))
            .collect();
        let store = self.store.clone();
        std::thread::spawn(move || {
            for (kind, p) in providers {
                let rec = store
                    .lock()
                    .ok()
                    .and_then(|s| s.record(kind.id(), id).cloned());
                if let Some(rec) = rec
                    && let Ok(files) = p.list()
                    && let Some(f) = files.into_iter().find(|f| f.id == rec.remote_id)
                    && p.trash(&f).is_ok()
                    && let Ok(mut s) = store.lock()
                {
                    let _ = s.forget(kind.id(), id);
                }
            }
        });
    }

    /// Drain finished background work. Call every frame; returns what to show the user.
    pub fn poll(&mut self) -> Vec<Event> {
        let mut out = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            match &ev {
                Event::Connected(k, r) => {
                    self.busy.remove(&format!("connect/{}", k.id()));
                    match r {
                        Ok(()) => self.note(crate::i18n::fill("Connected to {}", &[&k.name()])),
                        Err(e) => self.note(format!("{}: {e}", k.name())),
                    }
                }
                Event::Synced { kind, item, result } => match result {
                    Ok(o) => {
                        let what = match o.action {
                            Action::Nothing => "already up to date",
                            Action::Uploaded => "uploaded",
                            Action::Downloaded => "updated from the cloud",
                            Action::Merged => "merged with the cloud copy",
                            Action::RemoteGone => "deleted in the cloud, kept here",
                            Action::ConflictCopy(_) => {
                                "changed on both sides; saved beside the cloud copy as a Conflict Copy"
                            }
                        };
                        self.note(format!(
                            "{} ({}): {what}{}",
                            item.title,
                            kind.name(),
                            if o.conflicts.is_empty() {
                                String::new()
                            } else {
                                format!(", {} conflict(s) kept as copies", o.conflicts.len())
                            }
                        ));
                    }
                    Err(e) => self.note(format!("{} ({}): {e}", item.title, kind.name())),
                },
                Event::SyncAllDone { kind, ok, failed } => {
                    self.busy.remove(&format!("sync/{}", kind.id()));
                    self.note(format!(
                        "{}: {ok} synced{}",
                        kind.name(),
                        if *failed > 0 {
                            format!(", {failed} failed")
                        } else {
                            String::new()
                        }
                    ));
                }
                Event::Encrypted(r) => {
                    self.busy.remove("encrypt");
                    if r.is_ok() {
                        self.note("Encryption is on");
                    }
                }
                Event::PasswordChanged | Event::Unlocked(_) => {
                    self.busy.remove("encrypt");
                }
                Event::Link { title, result } => match result {
                    Ok(_) => self.note(crate::i18n::fill("Link for {title} copied", &[title])),
                    Err(e) => self.note(format!("{title}: {e}")),
                },
                Event::Listed(..) | Event::Downloaded { .. } | Event::OpenBrowser(_) => {}
            }
            out.push(ev);
        }
        out
    }

    pub fn conflicts_text(c: &[Conflict]) -> String {
        c.iter()
            .map(|c| match &c.kind {
                super::merge::ConflictKind::BothEdited { .. } => {
                    "a page edited on both sides (the cloud version was added as a copy)"
                        .to_string()
                }
                super::merge::ConflictKind::EditedVsDeleted => {
                    "a page deleted on one side and edited on the other (kept)".to_string()
                }
                super::merge::ConflictKind::Text => {
                    "a paragraph edited on both sides (both versions were kept, yours first)"
                        .to_string()
                }
                super::merge::ConflictKind::Setting(k) => {
                    format!("the setting '{k}' changed on both sides (yours was kept)")
                }
            })
            .collect::<Vec<_>>()
            .join("; ")
    }

    pub fn oauth_app_mut(&mut self, kind: Kind) -> Option<&mut OAuthApp> {
        match kind {
            Kind::Google => Some(&mut self.config.google),
            Kind::OneDrive => Some(&mut self.config.microsoft),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::archive::{NotebookAssets, load_notes_archive, save_notes_archive};
    use crate::model::document::{CoverStyle, Notebook, PaperSize, PaperTemplate, PaperTheme};
    use crate::model::ink::TextBox;

    fn wait_for<F: FnMut(&mut CloudManager) -> bool>(m: &mut CloudManager, mut done: F) {
        for _ in 0..400 {
            if done(m) {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("timed out; log: {:?}", m.log);
    }

    #[test]
    fn syncing_through_the_manager_uploads_and_reports_back() {
        let tmp = tempfile::tempdir().unwrap();
        let mut m = CloudManager::new(&tmp.path().join("cloud"));
        assert!(!m.is_connected(Kind::ICloud));
        assert!(m.provider(Kind::ICloud).is_err());
        m.config.icloud_dir = Some(tmp.path().join("iCloudDrive"));
        std::fs::create_dir_all(tmp.path().join("iCloudDrive")).unwrap();
        assert!(m.is_connected(Kind::ICloud));
        let nb = Notebook::new(
            "Chem: notes/2026",
            None,
            CoverStyle::NoCover,
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        );
        let path = tmp.path().join("chem.notes");
        save_notes_archive(&path, &nb, &NotebookAssets::default()).unwrap();
        let item = Item {
            id: nb.id,
            title: nb.title.clone(),
            path,
        };
        m.sync(Kind::ICloud, vec![item.clone()]);
        let mut events = Vec::new();
        wait_for(&mut m, |m| {
            events.extend(m.poll());
            !m.busy.contains("sync/folder")
        });
        assert!(
            events.iter().any(
                |e| matches!(e, Event::Synced { result: Ok(o), .. } if o.action == Action::Uploaded)
            ),
            "{events:?}"
        );
        assert!(m.is_synced(nb.id));
        let files = std::fs::read_dir(tmp.path().join("iCloudDrive/NoteTypeSys"))
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert_eq!(files.len(), 1);
        assert!(
            files[0].starts_with("Chem_ notes_2026 (") && files[0].ends_with(").notesysnote"),
            "unsafe characters are replaced: {files:?}"
        );
        // Syncing again reuses the name even if the title changed.
        m.sync(
            Kind::ICloud,
            vec![Item {
                title: "Renamed".into(),
                ..item.clone()
            }],
        );
        wait_for(&mut m, |m| {
            m.poll();
            !m.busy.contains("sync/folder")
        });
        assert_eq!(
            std::fs::read_dir(tmp.path().join("iCloudDrive/NoteTypeSys"))
                .unwrap()
                .count(),
            1
        );
        // Deleting the notebook sends the cloud copy to the service's trash.
        m.trash_remote(nb.id);
        wait_for(&mut m, |m| {
            m.poll();
            !m.is_synced(nb.id)
        });
        assert!(tmp.path().join("iCloudDrive/NoteTypeSys/.trash").is_dir());
    }

    #[test]
    fn closing_a_note_merges_with_newer_changes_from_another_computer() {
        let tmp = tempfile::tempdir().unwrap();
        let nb = Notebook::new(
            "Two computers",
            None,
            CoverStyle::NoCover,
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        );
        std::fs::create_dir_all(tmp.path().join("drive")).unwrap();
        let computer = |n: &str| {
            let mut m = CloudManager::new(&tmp.path().join(n));
            m.config.icloud_dir = Some(tmp.path().join("drive"));
            let path = tmp.path().join(format!("{n}.notes"));
            save_notes_archive(&path, &nb, &NotebookAssets::default()).unwrap();
            let item = Item {
                id: nb.id,
                title: nb.title.clone(),
                path,
            };
            (m, item)
        };
        let write = |item: &Item, text: &str| {
            let (mut nb, a) = load_notes_archive(&item.path).unwrap();
            nb.pages[0].text_boxes.push(TextBox {
                text: text.into(),
                ..Default::default()
            });
            save_notes_archive(&item.path, &nb, &a).unwrap();
        };
        let texts = |item: &Item| {
            let page = load_notes_archive(&item.path).unwrap().0.pages.remove(0);
            let mut t: Vec<_> = page.text_boxes.into_iter().map(|t| t.text).collect();
            t.sort();
            t
        };
        let quit = |(m, item): &mut (CloudManager, Item)| {
            m.sync_and_wait(Kind::ICloud, vec![item.clone()], Duration::from_secs(60));
        };
        let (mut a, mut b) = (computer("a"), computer("b"));
        quit(&mut a);
        quit(&mut b);
        write(&a.1, "from a");
        write(&b.1, "from b");
        quit(&mut a);
        // Closing a tab on the second one, which has not seen the change of the first.
        b.0.sync_closed(Kind::ICloud, vec![b.1.clone()]);
        wait_for(&mut b.0, |m| {
            m.poll();
            !m.busy.contains("sync/folder")
        });
        assert_eq!(texts(&b.1), ["from a", "from b"]);
        quit(&mut a);
        assert_eq!(texts(&a.1), ["from a", "from b"], "the cloud has both");
    }

    #[test]
    fn the_window_never_waits_for_a_transfer() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tmp.path().join("drive")).unwrap();
        let mut m = CloudManager::new(&tmp.path().join("cloud"));
        m.config.icloud_dir = Some(tmp.path().join("drive"));
        let item = Item {
            id: Uuid::new_v4(),
            title: "x".into(),
            path: tmp.path().join("x.notes"),
        };
        // As a worker does during a whole transfer. If anything below waited, it would never end.
        let store = m.store.clone();
        let transfer = store.lock().unwrap();
        let start = std::time::Instant::now();
        m.sync(Kind::ICloud, vec![item.clone()]);
        m.sync_closed(Kind::ICloud, vec![item.clone()]);
        m.share_link(Kind::ICloud, &item);
        m.trash_remote(item.id);
        m.sync_and_wait(Kind::ICloud, vec![item], Duration::from_millis(200));
        assert!(start.elapsed() < Duration::from_secs(5));
        drop(transfer);
    }

    #[test]
    fn services_picked_in_setup_switch_on_once_their_folder_exists_and_notes_land_in_it() {
        let tmp = tempfile::tempdir().unwrap();
        let (home, local) = (tmp.path().join("home"), tmp.path().join("local"));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&local).unwrap();
        std::fs::write(
            local.join(super::super::services::CHOICES_FILE),
            "{\"services\":[\"dropbox\",\"proton\"]}",
        )
        .unwrap();
        let mut m = CloudManager::new(&tmp.path().join("cloud"));
        m.places = Where {
            home: home.clone(),
            ..Where::default()
        };
        // Installed but not signed in yet: nothing to switch on, both are waiting.
        assert!(m.adopt_installer_choices(&local).is_empty());
        assert_eq!(
            m.waiting_for_signin(&local),
            vec![Service::Dropbox, Service::ProtonDrive]
        );
        assert!(!m.is_connected(Kind::Dropbox));
        // Dropbox signs in and creates its folder: it is switched on and gets a NoteTypeSys folder.
        std::fs::create_dir_all(home.join("Dropbox")).unwrap();
        assert_eq!(m.adopt_installer_choices(&local), vec![Service::Dropbox]);
        assert!(home.join("Dropbox/NoteTypeSys").is_dir());
        assert!(m.is_connected(Kind::Dropbox) && !m.is_connected(Kind::ProtonDrive));
        assert_eq!(m.waiting_for_signin(&local), vec![Service::ProtonDrive]);
        // A saved notebook is copied into it.
        let nb = Notebook::new(
            "Maths",
            None,
            CoverStyle::NoCover,
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        );
        let path = tmp.path().join("maths.notes");
        save_notes_archive(&path, &nb, &NotebookAssets::default()).unwrap();
        m.sync(
            Kind::Dropbox,
            vec![Item {
                id: nb.id,
                title: nb.title.clone(),
                path,
            }],
        );
        wait_for(&mut m, |m| {
            m.poll();
            !m.busy.contains("sync/dropbox")
        });
        let n = std::fs::read_dir(home.join("Dropbox/NoteTypeSys"))
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".notesysnote"))
            .count();
        assert_eq!(n, 1);
        // Turning it off sticks, even though Setup still lists it.
        m.disconnect(Kind::Dropbox);
        assert!(m.adopt_installer_choices(&local).is_empty());
        assert!(!m.is_connected(Kind::Dropbox));
        // The settings survive a restart.
        std::fs::create_dir_all(home.join("Proton Drive")).unwrap();
        assert_eq!(
            m.adopt_installer_choices(&local),
            vec![Service::ProtonDrive]
        );
        let mut again = CloudManager::new(&tmp.path().join("cloud"));
        again.places = Where {
            home,
            ..Where::default()
        };
        assert!(again.is_connected(Kind::ProtonDrive) && !again.is_connected(Kind::Dropbox));
    }

    #[test]
    fn a_service_without_a_client_id_explains_what_is_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let mut m = CloudManager::new(tmp.path());
        m.connect(Kind::Google);
        let mut msg = None;
        wait_for(&mut m, |m| {
            for e in m.poll() {
                if let Event::Connected(_, Err(e)) = e {
                    msg = Some(e);
                }
            }
            msg.is_some()
        });
        assert!(msg.unwrap().contains("no sign-in registration"));
        assert!(!m.busy.contains("connect/google"));
    }

    #[test]
    fn webdav_needs_its_password_and_keeps_it_in_the_vault_only() {
        let tmp = tempfile::tempdir().unwrap();
        let mut m = CloudManager::new(tmp.path());
        m.config.webdav_url = "http://127.0.0.1:1/dav".into();
        m.config.webdav_email = "me@example.com".into();
        m.save_config();
        assert!(!m.is_connected(Kind::WebDav));
        m.set_webdav_password("s3cret-pass").unwrap();
        assert!(m.is_connected(Kind::WebDav));
        for f in std::fs::read_dir(tmp.path())
            .unwrap()
            .filter_map(|e| e.ok())
        {
            if f.path().is_file() {
                let bytes = std::fs::read(f.path()).unwrap();
                assert!(
                    !String::from_utf8_lossy(&bytes).contains("s3cret-pass"),
                    "{:?} holds the password",
                    f.path()
                );
            }
        }
        m.disconnect(Kind::WebDav);
        assert!(!m.is_connected(Kind::WebDav));
    }

    #[test]
    fn file_names_are_made_safe() {
        assert_eq!(clean_name("a/b\\c:d*e?"), "a_b_c_d_e_");
        assert_eq!(clean_name("  "), "Notebook");
        assert_eq!(clean_name("..."), "Notebook");
    }
}
