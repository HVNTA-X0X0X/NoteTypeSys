//! `notesys-syncd`: Standalone headless & tray-ready multi-account sync daemon for NoteTypeSys.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SyncEntry {
    rel_path: String,
    sha256: String,
    byte_len: u64,
    modified_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct SyncManifest {
    account: String,
    updated_at: Option<DateTime<Utc>>,
    files: BTreeMap<String, SyncEntry>,
}

fn sha256_file(path: &Path) -> Result<(String, u64), String> {
    let bytes = fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let mut h = Sha256::new();
    h.update(&bytes);
    Ok((format!("{:x}", h.finalize()), bytes.len() as u64))
}

fn scan_vault(root: &Path, account: &str) -> Result<SyncManifest, String> {
    let mut files = BTreeMap::new();
    if root.is_dir()
        && let Ok(rd) = fs::read_dir(root)
    {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("notesysnote"))
                && let Some(name) = p.file_name().and_then(|n| n.to_str())
                && let Ok((sha256, byte_len)) = sha256_file(&p)
            {
                let modified_at = entry
                    .metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .map(DateTime::<Utc>::from)
                    .unwrap_or_else(Utc::now);
                files.insert(
                    name.to_owned(),
                    SyncEntry {
                        rel_path: name.to_owned(),
                        sha256,
                        byte_len,
                        modified_at,
                    },
                );
            }
        }
    }
    Ok(SyncManifest {
        account: account.to_owned(),
        updated_at: Some(Utc::now()),
        files,
    })
}

fn sync_once(local_dir: &Path, remote_dir: &Path, account: &str) -> Result<(usize, usize), String> {
    fs::create_dir_all(local_dir).map_err(|e| format!("create local dir: {e}"))?;
    fs::create_dir_all(remote_dir).map_err(|e| format!("create remote dir: {e}"))?;
    let local_m = scan_vault(local_dir, account)?;
    let remote_m = scan_vault(remote_dir, account)?;
    let mut pushed = 0usize;
    let mut pulled = 0usize;

    for (name, le) in &local_m.files {
        let should_push = match remote_m.files.get(name) {
            None => true,
            Some(re) => re.sha256 != le.sha256 && le.modified_at > re.modified_at,
        };
        if should_push {
            let src = local_dir.join(name);
            let dst = remote_dir.join(name);
            let tmp = remote_dir.join(format!("{name}.syncpart"));
            if fs::copy(&src, &tmp).is_ok() && fs::rename(&tmp, &dst).is_ok() {
                pushed += 1;
            }
        }
    }

    for (name, re) in &remote_m.files {
        let should_pull = match local_m.files.get(name) {
            None => true,
            Some(le) => le.sha256 != re.sha256 && re.modified_at > le.modified_at,
        };
        if should_pull {
            let src = remote_dir.join(name);
            let dst = local_dir.join(name);
            let tmp = local_dir.join(format!("{name}.syncpart"));
            if fs::copy(&src, &tmp).is_ok() && fs::rename(&tmp, &dst).is_ok() {
                pulled += 1;
            }
        }
    }

    let manifest_bytes = serde_json::to_vec_pretty(&local_m).map_err(|e| e.to_string())?;
    let _ = fs::write(remote_dir.join("sync_manifest.json"), manifest_bytes);
    Ok((pushed, pulled))
}

/// The folder the user has moved the library to.
fn chosen_folder() -> Option<PathBuf> {
    let file = dirs::data_local_dir()?
        .join("NoteTypeSys")
        .join("storage.json");
    let record: serde_json::Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    let path = record.get("path")?.as_str()?;
    (!path.is_empty()).then(|| PathBuf::from(path))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut account = "personal".to_owned();
    let mut local_dir: Option<PathBuf> = None;
    let mut remote_dir: Option<PathBuf> = None;
    let mut interval_secs: u64 = 15;
    let mut once = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--account" if i + 1 < args.len() => {
                account = args[i + 1].clone();
                i += 2;
            }
            "--local" if i + 1 < args.len() => {
                local_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--remote" if i + 1 < args.len() => {
                remote_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--interval" if i + 1 < args.len() => {
                interval_secs = args[i + 1].parse().unwrap_or(15).max(2);
                i += 2;
            }
            "--once" => {
                once = true;
                i += 1;
            }
            "--help" | "-h" => {
                println!(
                    "notesys-syncd v0.7.1 — Headless multi-account sync daemon for NoteTypeSys\n\
                     Usage: notesys-syncd [--account NAME] [--local DIR] [--remote DIR] [--interval SECS] [--once]"
                );
                return;
            }
            _ => i += 1,
        }
    }

    // A folder chosen in the settings of the app comes before the usual one.
    let chosen = std::env::var_os("NOTESYS_DATA_DIR").map(PathBuf::from);
    let base_docs = chosen.or_else(chosen_folder).unwrap_or_else(|| {
        dirs::document_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("NoteTypeSys")
    });
    let local = local_dir.unwrap_or_else(|| base_docs.join("accounts").join(&account));
    let remote = remote_dir.unwrap_or_else(|| base_docs.join("sync_mirror").join(&account));

    println!(
        "[notesys-syncd] account={account} local={} remote={} interval={interval_secs}s",
        local.display(),
        remote.display()
    );

    loop {
        match sync_once(&local, &remote, &account) {
            Ok((p, q)) if p > 0 || q > 0 => {
                println!("[notesys-syncd] synced ({account}): pushed={p} pulled={q}");
            }
            Ok(_) => {}
            Err(e) => eprintln!("[notesys-syncd] sync error: {e}"),
        }
        if once {
            break;
        }
        std::thread::sleep(Duration::from_secs(interval_secs));
    }
}
