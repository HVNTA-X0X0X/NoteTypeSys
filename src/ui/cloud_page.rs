//! Settings > Cloud & Sync: connect Google Drive, OneDrive, iCloud Drive or a WebDAV document
//! system, sync notebooks, get notebooks from the cloud, and the things kept on this computer
//! (recents, pins, watched folders, tags). Also the glue that applies background results.

use egui::{RichText, Ui};
use uuid::Uuid;
use zeroize::Zeroizing;

use super::state::NoteSysApp;
use super::theme::*;
use super::widgets::{action_button, group, nav_row, row, segmented, switch, value};
use crate::cloud::manager::{Event, Item, Kind};
use crate::cloud::provider::RemoteFile;
use crate::model::archive::notebook_archive_path;

/// Text fields and lists the page keeps between frames.
#[derive(Default)]
pub struct CloudUi {
    crypt: Crypt,
    webdav_password: String,
    remote: Option<(Kind, Result<Vec<RemoteFile>, String>)>,
    tag_notebook: Option<Uuid>,
    tag_text: String,
    tag_filter: Option<String>,
    found_files: Vec<std::path::PathBuf>,
}

/// Validate an external URL before handing it to the OS or browser.
/// Strictly permits only `https` and `http` (plus `mailto`/`tel` when `allow_contact` is true)
/// and rejects control characters to prevent protocol-handler execution or UNC NTLM leaks.
pub fn validate_external_url(raw: &str, allow_contact: bool) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return None;
    }
    let parsed = url::Url::parse(trimmed).ok()?;
    let ok_scheme = match parsed.scheme() {
        "https" | "http" => true,
        "mailto" | "tel" => allow_contact,
        _ => false,
    };
    ok_scheme.then(|| parsed.to_string())
}

/// Safely open an external link through egui after strict scheme validation.
pub fn safe_open_url(ctx: &egui::Context, raw: &str) -> bool {
    if let Some(clean) = validate_external_url(raw, true) {
        ctx.open_url(egui::OpenUrl::new_tab(clean));
        true
    } else {
        false
    }
}

pub fn open_url(url: &str) {
    let Some(clean) = validate_external_url(url, false) else {
        return;
    };
    let _ = std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", &clean])
        .spawn();
}

/// The notebooks that can be synced: everything in the library that is not in the Recycling Bin.
pub fn sync_items(app: &NoteSysApp) -> Vec<Item> {
    app.library
        .notebooks
        .iter()
        .filter(|n| !n.trashed)
        .map(|n| Item {
            id: n.id,
            title: n.title.clone(),
            path: notebook_archive_path(n.id),
        })
        .collect()
}

fn connected(app: &NoteSysApp) -> Vec<Kind> {
    Kind::ALL
        .into_iter()
        .filter(|k| app.cloud.is_connected(*k))
        .collect()
}

/// Save open copies first (the file on disk is what gets synced), then sync in the background.
pub fn start_sync(app: &mut NoteSysApp, kinds: &[Kind], items: Vec<Item>) {
    for (i, d) in app
        .open_docs
        .iter()
        .enumerate()
        .map(|(i, d)| (i, d.dirty && items.iter().any(|it| it.id == d.notebook.id)))
        .collect::<Vec<_>>()
    {
        if d {
            app.save_open_doc(i);
        }
    }
    for k in kinds {
        app.cloud.sync(*k, items.clone());
    }
}

/// Apply what the background threads reported. Call once a frame.
pub fn tick(app: &mut NoteSysApp, ctx: &egui::Context) {
    if !app.cloud.busy.is_empty() {
        ctx.request_repaint_after(std::time::Duration::from_millis(300));
    }
    adopt_choices(app, ctx);
    run_auto_sync(app, ctx);
    for ev in app.cloud.poll() {
        match ev {
            Event::OpenBrowser(url) => {
                open_url(&url);
                app.notify("Finish signing in in your browser, then come back here");
            }
            Event::Connected(kind, Ok(())) => {
                // Signing in starts a first sync of every note, then auto-save takes over.
                app.notify(format!("Connected & saved to {} \u{2713}", kind.name()));
                let items = sync_items(app);
                app.autosync.started(1);
                app.autosync_batch = items.iter().map(|i| i.id).collect();
                start_sync(app, &[kind], items);
            }
            Event::Encrypted(Ok(code)) => {
                app.cloud_ui.crypt = Crypt {
                    code: Some(code),
                    ..Crypt::default()
                };
                sync_everything(app);
            }
            Event::Encrypted(Err(e)) => app.cloud_ui.crypt.problem = Some(e),
            Event::PasswordChanged => {
                app.cloud_ui.crypt = Crypt::default();
                app.notify("Password changed. The recovery code stays the same");
                sync_everything(app);
            }
            Event::Unlocked(kind) => {
                app.cloud_ui.crypt = Crypt::default();
                app.notify(format!("{} is unlocked", kind.name()));
                sync_everything(app);
            }
            Event::Connected(kind, Err(e)) => app.notify(format!("{}: {e}", kind.name())),
            Event::Synced {
                item,
                result: Ok(o),
                ..
            } => {
                if o.local_changed {
                    app.reload_open_notebook(item.id);
                }
                if !o.conflicts.is_empty() {
                    app.notify(format!(
                        "{}: {}",
                        item.title,
                        crate::cloud::manager::CloudManager::conflicts_text(&o.conflicts)
                    ));
                }
            }
            Event::Synced {
                item,
                result: Err(e),
                ..
            } => {
                app.autosync_last_error = Some(e.clone());
                app.notify(format!("Sync of {} failed: {e}", item.title));
            }
            Event::SyncAllDone { kind, ok, failed } => {
                let providers = vec![kind.name().to_string()];
                if failed == 0 {
                    app.autosync.finished(true, false, "", providers);
                    app.autosync_last_error = None;
                } else {
                    let msg = app
                        .autosync_last_error
                        .clone()
                        .unwrap_or_else(|| "sync failed".into());
                    let offline = crate::cloud::autosync::is_offline_error(&msg);
                    app.autosync.finished(false, offline, &msg, providers);
                    // Try again soon; the notes are safe locally.
                    let ids = std::mem::take(&mut app.autosync_batch);
                    app.autosync.retry_later(&ids, std::time::Instant::now());
                }
                // Success is shown on the notebook's tab (the orb turns into a green check); only trouble gets a banner.
                if failed > 0 {
                    app.notify(format!(
                        "{}: {ok} synced, {failed} failed (see Settings > Cloud & Sync)",
                        kind.name()
                    ));
                }
            }
            Event::Link {
                title,
                result: Ok(url),
            } => {
                ctx.copy_text(url);
                app.notify(format!("Share link for {title} copied"));
            }
            Event::Link {
                title,
                result: Err(e),
            } => app.notify(format!("No share link for {title}: {e}")),
            Event::Listed(kind, r) => app.cloud_ui.remote = Some((kind, r)),
            Event::Downloaded {
                name,
                result: Ok(path),
            } => {
                app.open_file_argument(path);
                app.notify(format!("Got {name} from the cloud"));
            }
            Event::Downloaded {
                name,
                result: Err(e),
            } => app.notify(format!("Could not get {name}: {e}")),
        }
    }
}

/// Names of the services notes are being kept in.
pub fn connected_names(app: &NoteSysApp) -> Vec<String> {
    connected(app)
        .into_iter()
        .map(|k| k.name().to_string())
        .collect()
}

/// A note was saved on disk: queue it for the cloud (debounced).
pub fn note_saved(app: &mut NoteSysApp, id: Uuid) {
    if app.cloud.any_connected() {
        app.autosync.changed(id, std::time::Instant::now());
    }
}

/// Push closed/exiting notebook(s) to every connected cloud service, overwriting remote with the latest local version.
pub fn push_closed_note_overwrite(app: &mut NoteSysApp, ids: &[Uuid], blocking: bool) {
    if ids.is_empty() || app.cloud.config.paused || !app.cloud.any_connected() {
        return;
    }
    let kinds = connected(app);
    if kinds.is_empty() {
        return;
    }
    let items: Vec<Item> = sync_items(app)
        .into_iter()
        .filter(|i| ids.contains(&i.id))
        .collect();
    if items.is_empty() {
        return;
    }
    app.autosync.started(kinds.len());
    app.autosync_batch = items.iter().map(|i| i.id).collect();
    for k in kinds {
        if blocking {
            app.cloud
                .push_overwrite_blocking(k, items.clone(), std::time::Duration::from_secs(8));
        } else {
            app.cloud.push_overwrite(k, items.clone());
        }
    }
}

/// Push notes whose quiet period is over to every connected service.
fn run_auto_sync(app: &mut NoteSysApp, ctx: &egui::Context) {
    if app.cloud.config.paused || !app.cloud.any_connected() {
        return;
    }
    let kinds = connected(app);
    let now = std::time::Instant::now();
    if let Some(due) = app.autosync.next_due() {
        ctx.request_repaint_after(
            due.saturating_duration_since(now)
                .max(std::time::Duration::from_millis(50)),
        );
    }
    // One batch at a time per service: later changes wait in the queue.
    if kinds.iter().any(|k| app.cloud.is_sync_busy(*k)) {
        return;
    }
    let due = app.autosync.take_due(now);
    if due.is_empty() {
        return;
    }
    let items: Vec<Item> = sync_items(app)
        .into_iter()
        .filter(|i| due.contains(&i.id))
        .collect();
    if items.is_empty() {
        return;
    }
    app.autosync.started(kinds.len());
    app.autosync_batch = items.iter().map(|i| i.id).collect();
    start_sync(app, &kinds, items);
}

/// Dropbox, Proton Drive and the desktop apps of Google Drive / OneDrive: NoteTypeSys saves into
/// `<their folder>\NoteTypeSys`, and the app does the uploading.
fn desktop_apps(ui: &mut Ui, app: &mut NoteSysApp) {
    group(
        ui,
        "Desktop apps",
        "Notes are also copied into a \"NoteTypeSys\" folder inside the folder these programs keep in sync, so their own app uploads them. Setup can install them for you; here you can switch each on.",
        |ui| {
            for (i, kind) in [
                Kind::Dropbox,
                Kind::ProtonDrive,
                Kind::GoogleFolder,
                Kind::OneDriveFolder,
            ]
            .into_iter()
            .enumerate()
            {
                let Some(svc) = kind.desktop_service() else {
                    continue;
                };
                row(ui, i == 0, svc.name(), |ui| {
                    let folder = app.cloud.desktop_folder(kind);
                    if app.cloud.is_connected(kind) {
                        let where_ = folder
                            .map(|f| {
                                crate::cloud::services::notesys_folder(&f)
                                    .display()
                                    .to_string()
                            })
                            .unwrap_or_default();
                        super::nsm::status_badge(
                            ui,
                            notesys_design_system::nsm::ControlStatus::Success,
                            "Active",
                        );
                        ui.label(
                            RichText::new(format!("Saving to {where_}"))
                                .size(FONT_ROW)
                                .color(text_secondary()),
                        );
                        if action_button(ui, None, "Turn off", false).clicked() {
                            app.cloud.disconnect(kind);
                        }
                    } else if folder.is_some() {
                        if action_button(ui, None, "Turn on", false).clicked() {
                            app.cloud.connect(kind);
                        }
                    } else {
                        ui.label(
                            RichText::new("Not installed or not signed in")
                                .size(FONT_ROW)
                                .color(text_muted()),
                        );
                        if action_button(ui, None, "Install", false).clicked() {
                            install_with_winget(app, svc);
                        }
                    }
                });
            }
            let local = dirs::data_local_dir()
                .unwrap_or_default()
                .join("NoteTypeSys");
            let waiting = app.cloud.waiting_for_signin(&local);
            if !waiting.is_empty() {
                let names: Vec<&str> = waiting.iter().map(|s| s.name()).collect();
                row(ui, false, "Waiting", |ui| {
                    ui.label(RichText::new(format!("Chosen in Setup: {}. Open the app and sign in; NoteTypeSys then starts saving there.", names.join(", "))).size(FONT_ROW).color(text_muted()));
                });
            }
        },
    );
}

/// Install a service's desktop app with winget, in its own window so any prompt is visible.
fn install_with_winget(app: &mut NoteSysApp, svc: crate::cloud::services::Service) {
    let mut cmd = std::process::Command::new("winget");
    cmd.args(svc.winget_args());
    match cmd.spawn() {
        Ok(_) => app.notify(format!("Installing {} with winget. Sign in to it when it opens; NoteTypeSys switches it on by itself.", svc.name())),
        Err(e) => app.notify(format!("Could not start winget: {e}")),
    }
}

/// Check, every 20 seconds, whether a service picked in Setup has become usable (its app installed
/// and signed in, so its folder exists), and switch it on with a first sync.
fn adopt_choices(app: &mut NoteSysApp, ctx: &egui::Context) {
    let now = ctx.input(|i| i.time);
    let key = egui::Id::unique("adopt_choices_at");
    if now - ctx.data(|d| d.get_temp::<f64>(key)).unwrap_or(-100.0) < 20.0 {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(key, now));
    let local = dirs::data_local_dir()
        .unwrap_or_default()
        .join("NoteTypeSys");
    for svc in app.cloud.adopt_installer_choices(&local) {
        if let Some(kind) = Kind::for_service(svc) {
            app.notify(format!("Saving to {} too \u{2713}", svc.name()));
            let items = sync_items(app);
            app.autosync.started(1);
            app.autosync_batch = items.iter().map(|i| i.id).collect();
            start_sync(app, &[kind], items);
        }
    }
}

/// The three buttons: connect iCloud, Google Drive or OneDrive, and see where each stands.
fn three_buttons(ui: &mut Ui, app: &mut NoteSysApp) {
    let icloud_kind = if app.cloud.effective().cloudkit.is_set() {
        Kind::CloudKit
    } else {
        Kind::ICloud
    };
    group(
        ui,
        "Save to the cloud",
        "Sign in once on the web page that opens. From then on, notes are saved there a few seconds after every change, and always on this computer too.",
        |ui| {
            for (i, (kind, label)) in [
                (icloud_kind, "iCloud"),
                (Kind::Google, "Google Drive"),
                (Kind::OneDrive, "OneDrive"),
            ]
            .into_iter()
            .enumerate()
            {
                row(ui, i == 0, label, |ui| {
                    let on = app.cloud.is_connected(kind);
                    let busy = app.cloud.busy.contains(&format!("connect/{}", kind.id()));
                    if on {
                        ui.label(
                            RichText::new("Connected")
                                .size(FONT_ROW)
                                .color(accent_ink()),
                        );
                        if action_button(ui, None, "Disconnect", false).clicked() {
                            app.cloud.disconnect(kind);
                        }
                    } else if ui
                        .add_enabled_ui(!busy, |ui| {
                            let label = if busy {
                                "Waiting for sign-in\u{2026}"
                            } else {
                                "Connect\u{2026}"
                            };
                            action_button(ui, None, label, false)
                        })
                        .inner
                        .clicked()
                    {
                        app.cloud.connect(kind);
                    }
                });
            }
            let names = connected_names(app);
            row(ui, false, "Status", |ui| {
                ui.label(
                    RichText::new(app.autosync.status(&names).text())
                        .size(FONT_ROW)
                        .color(text_secondary()),
                );
            });
        },
    );
}

pub fn page(ui: &mut Ui, app: &mut NoteSysApp) {
    use super::settings::SettingsPage;

    if let Some(e) = app.cloud.vault_error.clone() {
        group(
            ui,
            "",
            &format!("Cloud sign-in does not work, because the vault for it cannot be opened: {e}"),
            |ui| {
                row(ui, true, "Sign-in", |ui| value(ui, "Not available"));
            },
        );
    }
    three_buttons(ui, app);
    desktop_apps(ui, app);
    sync_card(ui, app);
    crypt_card(ui, app);
    folder_card(ui, app);
    group(ui, "More", "", |ui| {
        let folder = &app.export_backup.backup_folder;
        let backs_up = if folder.is_some() { "Every day" } else { "Off" };
        if nav_row(ui, true, SettingsPage::Backup.title(), backs_up) {
            app.overlays_ui.settings_page = SettingsPage::Backup;
        }
        if nav_row(ui, false, SettingsPage::CloudAdvanced.title(), "") {
            app.overlays_ui.settings_page = SettingsPage::CloudAdvanced;
        }
        row(ui, false, "Deleted notebooks", |ui| {
            value(ui, "30 days in the Trash, then gone")
        });
    });
    group(
        ui,
        "Sign-in",
        "NoteTypeSys has no server. It talks straight to the service you choose, and Windows keeps the sign-in encrypted on this computer.",
        |ui| {
            row(ui, true, "All cloud services", |ui| {
                let kinds = [Kind::Google, Kind::OneDrive, Kind::CloudKit, Kind::WebDav];
                let signed_in = kinds.iter().any(|k| app.cloud.is_connected(*k));
                let out = |ui: &mut Ui| action_button(ui, None, "Sign out everywhere", false);
                if ui.add_enabled_ui(signed_in, out).inner.clicked() {
                    for k in kinds {
                        app.cloud.disconnect(k);
                    }
                    app.cloud.clear_vault();
                    app.notify("Signed out of all cloud services");
                }
            });
        },
    );
}

/// Own keys for the services, servers with WebDAV, watched folders, pins and tags.
pub fn advanced(ui: &mut Ui, app: &mut NoteSysApp) {
    oauth_card(
        ui,
        app,
        Kind::Google,
        "Google Drive",
        "Create an OAuth client of type \u{201c}Desktop app\u{201d} in the Google Cloud console, under Credentials, turn on the Drive API and paste its client ID here. NoteTypeSys only sees the files it made itself, in a \u{201c}NoteTypeSys\u{201d} folder.",
    );
    oauth_card(
        ui,
        app,
        Kind::OneDrive,
        "OneDrive",
        "Register an app in Microsoft Entra as a public client with the redirect address http://localhost, add the permission Files.ReadWrite and paste its application ID here.",
    );
    icloud_card(ui, app);
    webdav_card(ui, app);
    local_card(ui, app);
}

fn status_row(ui: &mut Ui, app: &NoteSysApp, kind: Kind, first: bool) {
    let busy = app.cloud.busy.contains(&format!("connect/{}", kind.id()));
    row(ui, first, "Status", |ui| {
        let (text, color) = if busy {
            ("Waiting\u{2026}", text_muted())
        } else if app.cloud.is_connected(kind) {
            ("Connected", accent_color())
        } else {
            ("Not connected", text_muted())
        };
        ui.label(RichText::new(text).size(FONT_ROW).color(color));
    });
}

fn oauth_card(ui: &mut Ui, app: &mut NoteSysApp, kind: Kind, title: &str, help: &str) {
    group(ui, title, help, |ui| {
        status_row(ui, app, kind, true);
        let mut changed = false;
        row(ui, false, "Client ID", |ui| {
            if let Some(a) = app.cloud.oauth_app_mut(kind) {
                changed |= ui
                    .add(
                        crate::ui::theme::line_edit(&mut a.client_id)
                            .desired_width(300.0)
                            .hint_text("paste the client ID"),
                    )
                    .changed();
            }
        });
        if kind == Kind::Google {
            row(ui, false, "Client secret", |ui| {
                if let Some(a) = app.cloud.oauth_app_mut(kind) {
                    let mut s = a.client_secret.clone().unwrap_or_default();
                    if ui
                        .add(
                            crate::ui::theme::line_edit(&mut s)
                                .password(true)
                                .desired_width(200.0),
                        )
                        .changed()
                    {
                        a.client_secret = if s.is_empty() { None } else { Some(s) };
                        changed = true;
                    }
                }
            });
        }
        row(ui, false, "", |ui| {
            let on = app.cloud.is_connected(kind);
            if on {
                if action_button(ui, None, "Disconnect", false).clicked() {
                    app.cloud.disconnect(kind);
                }
            } else if action_button(ui, None, "Connect\u{2026}", false).clicked() {
                app.cloud.connect(kind);
            }
        });
        if changed {
            app.cloud.save_config();
        }
    });
}

fn cloudkit_card(ui: &mut Ui, app: &mut NoteSysApp) {
    group(
        ui,
        "iCloud with your own container",
        "NoteTypeSys saves to your private iCloud database through CloudKit JS. Apple only offers that to web pages, so NoteTypeSys opens a small page in your browser and iCloud syncs while that tab stays open. Needs a free CloudKit container, an API token and the page's address allowed in Apple's CloudKit Dashboard (see docs/CLOUD_SETUP.md). Leave empty to use the iCloud Drive folder below instead.",
        |ui| {
            let mut changed = false;
            row(ui, true, "Container", |ui| {
                changed |= ui
                    .add(
                        crate::ui::theme::line_edit(&mut app.cloud.config.cloudkit.container)
                            .desired_width(280.0)
                            .hint_text("iCloud.com.yourname.notesys"),
                    )
                    .changed();
            });
            row(ui, false, "API token", |ui| {
                changed |= ui
                    .add(
                        crate::ui::theme::line_edit(&mut app.cloud.config.cloudkit.api_token)
                            .desired_width(280.0)
                            .password(true),
                    )
                    .changed();
            });
            row(ui, false, "Environment", |ui| {
                let mut prod = app.cloud.config.cloudkit.environment == "production";
                if segmented(
                    ui,
                    &mut prod,
                    &[(false, "Development"), (true, "Production")],
                ) {
                    app.cloud.config.cloudkit.environment = if prod {
                        "production".into()
                    } else {
                        "development".into()
                    };
                    changed = true;
                }
            });
            row(ui, false, "Page address", |ui| {
                ui.label(
                    RichText::new(format!(
                        "http://127.0.0.1:{}",
                        app.cloud.config.cloudkit.port
                    ))
                    .size(FONT_ROW)
                    .color(text_secondary()),
                );
            });
            if changed {
                app.cloud.save_config();
            }
        },
    );
}

fn icloud_card(ui: &mut Ui, app: &mut NoteSysApp) {
    cloudkit_card(ui, app);
    group(
        ui,
        "iCloud Drive",
        "Apple has no cloud interface for other programs, so NoteTypeSys uses the iCloud Drive folder that iCloud for Windows (or a Mac) keeps in sync. Notebooks are copied into its \"NoteTypeSys\" folder and Apple's software does the uploading. Share links are made in File Explorer.",
        |ui| {
            status_row(ui, app, Kind::ICloud, true);
            row(ui, false, "Folder", |ui| {
                if let Some(d) = &app.cloud.config.icloud_dir {
                    ui.label(
                        RichText::new(d.display().to_string())
                            .size(FONT_ROW)
                            .color(text_secondary()),
                    );
                }
            });
            row(ui, false, "", |ui| {
                if app.cloud.is_connected(Kind::ICloud)
                    && action_button(ui, None, "Disconnect", false).clicked()
                {
                    app.cloud.disconnect(Kind::ICloud);
                }
                if action_button(ui, None, "Choose folder\u{2026}", false).clicked()
                    && let Some(p) = rfd::FileDialog::new().pick_folder()
                {
                    app.cloud.config.icloud_dir = Some(p);
                    app.cloud.save_config();
                }
                if app.cloud.config.icloud_dir.is_none()
                    && let Some(s) = app.cloud.icloud_suggestion()
                    && action_button(ui, None, "Use iCloud Drive", false)
                        .on_hover_text(s.display().to_string())
                        .clicked()
                {
                    app.cloud.config.icloud_dir = Some(s);
                    app.cloud.save_config();
                }
            });
        },
    );
}

fn webdav_card(ui: &mut Ui, app: &mut NoteSysApp) {
    group(
        ui,
        "WebDAV",
        "For Nextcloud, ownCloud, a company DMS or any server that offers WebDAV. Sign in with your email and password (or an app password). The password is stored encrypted, never in a settings file. Share links work with Nextcloud and ownCloud.",
        |ui| {
            status_row(ui, app, Kind::WebDav, true);
            let mut changed = false;
            row(ui, false, "Server address", |ui| {
                changed |= ui
                    .add(
                        crate::ui::theme::line_edit(&mut app.cloud.config.webdav_url)
                            .desired_width(300.0)
                            .hint_text("https://cloud.example.com/remote.php/dav/files/you"),
                    )
                    .changed();
            });
            row(ui, false, "Email", |ui| {
                changed |= ui
                    .add(
                        crate::ui::theme::line_edit(&mut app.cloud.config.webdav_email)
                            .desired_width(240.0),
                    )
                    .changed();
            });
            row(ui, false, "Password", |ui| {
                ui.add(
                    crate::ui::theme::line_edit(&mut app.cloud_ui.webdav_password)
                        .password(true)
                        .desired_width(240.0)
                        .hint_text(if app.cloud.is_connected(Kind::WebDav) {
                            "saved"
                        } else {
                            ""
                        }),
                );
            });
            row(ui, false, "", |ui| {
                if app.cloud.is_connected(Kind::WebDav)
                    && action_button(ui, None, "Disconnect", false).clicked()
                {
                    app.cloud.disconnect(Kind::WebDav);
                }
                if action_button(ui, None, "Sign in", false).clicked() {
                    if !app.cloud_ui.webdav_password.is_empty() {
                        let pw = std::mem::take(&mut app.cloud_ui.webdav_password);
                        if let Err(e) = app.cloud.set_webdav_password(&pw) {
                            app.notify(e.to_string());
                        }
                    }
                    app.cloud.save_config();
                    app.cloud.connect(Kind::WebDav);
                }
            });
            if changed {
                app.cloud.save_config();
            }
        },
    );
}

fn sync_card(ui: &mut Ui, app: &mut NoteSysApp) {
    let kinds = connected(app);
    group(
        ui,
        "Sync",
        "A notebook changed on two computers is merged page by page; if the same page was changed on both, both versions are kept. Before anything is replaced, a copy of your file is kept in the cloud folder's backups.",
        |ui| {
            if kinds.is_empty() {
                row(ui, true, "Connect a service above to start syncing", |_| {});
            }
            for (i, kind) in kinds.iter().enumerate() {
                let busy = app.cloud.busy.contains(&format!("sync/{}", kind.id()));
                row(ui, i == 0, kind.name(), |ui| {
                    if ui
                        .add_enabled_ui(!busy, |ui| {
                            let label = if busy { "Syncing\u{2026}" } else { "Sync all" };
                            action_button(ui, None, label, false)
                        })
                        .inner
                        .clicked()
                    {
                        let items = sync_items(app);
                        start_sync(app, &[*kind], items);
                    }
                    if action_button(ui, None, "Get from cloud\u{2026}", false).clicked() {
                        app.cloud.list_remote(*kind);
                    }
                });
            }
            if let Some((kind, r)) = app.cloud_ui.remote.clone() {
                match r {
                    Err(e) => row(ui, false, &e, |_| {}),
                    Ok(files) if files.is_empty() => {
                        row(
                            ui,
                            false,
                            &format!("{} has no notebooks yet", kind.name()),
                            |_| {},
                        );
                    }
                    Ok(files) => {
                        for f in files {
                            row(ui, false, f.name.trim_end_matches(".notes"), |ui| {
                                if action_button(ui, None, "Get", false).clicked() {
                                    let dir = crate::cloud::cloud_dir().join("downloads");
                                    let _ = std::fs::create_dir_all(&dir);
                                    app.cloud.download(kind, f.clone(), dir.join(&f.name));
                                }
                                ui.label(
                                    RichText::new(format!("{:.1} MB", f.size as f64 / 1_048_576.0))
                                        .size(FONT_ROW)
                                        .color(text_muted()),
                                );
                            });
                        }
                    }
                }
            }
            for line in app.cloud.log.iter().rev().take(5) {
                row(ui, false, line, |_| {});
            }
        },
    );
}

/// Bring Knowledge and its folder of Markdown files in step, when nobody is typing.
pub fn follow_folder(app: &mut NoteSysApp) {
    let quiet = app.study.read_pages_at.is_none();
    let Some(news) = app.knowledge_folder.poll(&mut app.knowledge_space, quiet) else {
        return;
    };
    let pages = |n: usize| format!("{n} page{}", if n == 1 { "" } else { "s" });
    let text = match news {
        n if n.conflicts > 0 => format!(
            "{} changed here and in the folder. Both versions are kept",
            pages(n.conflicts)
        ),
        n if n.added > 0 => format!("{} added from the folder", pages(n.added)),
        n if n.binned > 0 => format!(
            "{} moved to Trash, because the file was deleted",
            pages(n.binned)
        ),
        _ => return,
    };
    app.notify(text);
}

/// The cloud button: work offline, go online again and send what has changed, or set a cloud up.
pub fn toggle_offline(app: &mut NoteSysApp) {
    if !app.cloud.any_connected() {
        app.overlays_ui.settings_open = true;
        app.overlays_ui.settings_page = super::settings::SettingsPage::Cloud;
        return;
    }
    let paused = !app.cloud.config.paused;
    app.cloud.config.paused = paused;
    app.cloud.save_config();
    if paused {
        app.notify("Working offline. Changes stay on this computer until you go online");
    } else {
        app.notify("Online again. Sending your changes");
        sync_everything(app);
    }
}

fn sync_everything(app: &mut NoteSysApp) {
    let (kinds, items) = (connected(app), sync_items(app));
    start_sync(app, &kinds, items);
}

/// What is typed and shown in the group for encryption.
#[derive(Default)]
pub struct Crypt {
    asks: bool,
    off: bool,
    password: Zeroizing<String>,
    again: Zeroizing<String>,
    unlock: Zeroizing<String>,
    code: Option<String>,
    problem: Option<String>,
}

fn secret_field(ui: &mut Ui, text: &mut String, hint: &str) {
    ui.add(
        crate::ui::theme::line_edit(text)
            .password(true)
            .desired_width(240.0)
            .hint_text(hint),
    );
}

fn crypt_card(ui: &mut Ui, app: &mut NoteSysApp) {
    use crate::cloud::sealed::MIN_PASSWORD;
    let on = app.cloud.is_encrypted();
    let busy = app.cloud.busy.contains("encrypt");
    let locked = app.cloud.locked();
    let mut now = std::mem::take(&mut app.cloud_ui.crypt);
    let c = &mut now;
    let mut said = None;
    let footer = if c.code.is_some() {
        "This code opens your notebooks if you forget the password. It is shown only once. Without the password and the code nobody can read your cloud copies, not even you."
    } else if c.off {
        "Your notebooks are uploaded readable again. Turn encryption off on your other computers first, or they encrypt the files again."
    } else {
        "Notebooks and their names are encrypted on this computer before they are uploaded, so the service cannot read them. It still sees how many files there are, how large they are and when they change. Readable copies from before stay in the service's own bin and version history until you empty it."
    };
    group(ui, "End-to-end encryption", footer, |ui| {
        if let Some(code) = c.code.clone() {
            row(ui, true, "Recovery code", |ui| {
                ui.label(RichText::new(&code).monospace().size(FONT_ROW));
            });
            row(ui, false, "", |ui| {
                if action_button(ui, None, "I have saved it", true).clicked() {
                    c.code = None;
                }
                if action_button(ui, None, "Save to a file\u{2026}", false).clicked()
                    && let Some(to) = rfd::FileDialog::new()
                        .set_file_name("NoteTypeSys recovery code.txt")
                        .save_file()
                {
                    let text = format!("NoteTypeSys recovery code\r\n\r\n{code}\r\n");
                    said = Some(match std::fs::write(&to, text) {
                        Ok(()) => format!("Saved to {}", to.display()),
                        Err(e) => format!("Could not save the code: {e}"),
                    });
                }
                if action_button(ui, None, "Copy", false).clicked() {
                    ui.ctx().copy_text(code.clone());
                    said = Some("Copied".into());
                }
            });
            return;
        }
        let mut first = true;
        for kind in locked {
            row(ui, first, &format!("{} is encrypted", kind.name()), |ui| {
                let ready = !busy && !c.unlock.is_empty();
                let go = ui.add_enabled_ui(ready, |ui| {
                    action_button(
                        ui,
                        None,
                        if busy { "Opening\u{2026}" } else { "Unlock" },
                        true,
                    )
                });
                secret_field(ui, &mut c.unlock, "Password or recovery code");
                if go.inner.clicked() {
                    c.problem = None;
                    app.cloud.unlock(kind, std::mem::take(&mut c.unlock));
                }
            });
            first = false;
        }
        if !c.asks {
            let label = if on {
                "Cloud copies are encrypted"
            } else {
                "Encrypt cloud copies"
            };
            row(ui, first, label, |ui| {
                if c.off {
                    if action_button(ui, None, "Turn off", false).clicked() {
                        app.cloud.decrypt();
                        c.off = false;
                        sync_everything(app);
                    }
                    if action_button(ui, None, "Keep it on", true).clicked() {
                        c.off = false;
                    }
                } else if on {
                    c.off = action_button(ui, None, "Turn off\u{2026}", false).clicked();
                    c.asks = action_button(ui, None, "Change password\u{2026}", false).clicked();
                } else {
                    c.asks = action_button(ui, None, "Turn on\u{2026}", false).clicked();
                }
            });
        } else {
            row(ui, first, "New password", |ui| {
                let hint = format!("At least {MIN_PASSWORD} characters");
                secret_field(ui, &mut c.password, &hint);
            });
            if !c.password.is_empty() {
                row(ui, false, "", |ui| {
                    crate::ui::password::meter(ui, &c.password, 240.0);
                });
            }
            row(ui, false, "Once more", |ui| {
                secret_field(ui, &mut c.again, "");
            });
            let long = c.password.chars().count() >= MIN_PASSWORD;
            let same = c.password == c.again;
            row(ui, false, "", |ui| {
                let go = ui.add_enabled_ui(long && same && !busy, |ui| {
                    let label = match (busy, on) {
                        (true, _) => "Working\u{2026}",
                        (false, true) => "Change password",
                        (false, false) => "Encrypt",
                    };
                    action_button(ui, None, label, true)
                });
                if go.inner.clicked() {
                    c.problem = None;
                    let password = std::mem::take(&mut c.password);
                    if on {
                        app.cloud.change_password(password);
                    } else {
                        app.cloud.encrypt(password);
                    }
                }
                if action_button(ui, None, "Cancel", false).clicked() {
                    *c = Crypt::default();
                }
                if long && !same && !c.again.is_empty() {
                    ui.label(
                        RichText::new("The passwords differ")
                            .size(12.0)
                            .color(text_secondary()),
                    );
                }
            });
        }
        if let Some(p) = &c.problem {
            row(ui, false, p, |_| {});
        }
    });
    app.cloud_ui.crypt = now;
    if let Some(s) = said {
        app.notify(s);
    }
}

fn folder_card(ui: &mut Ui, app: &mut NoteSysApp) {
    let (mut choose, mut stop, mut open) = (false, false, false);
    let folder = &app.knowledge_folder;
    group(
        ui,
        "Knowledge as Markdown files",
        "Every page is a plain .md file in a folder you choose. Changes go both ways, so you can write in any other editor too. If a page changes in both places, both versions are kept. Deleted files go to a .trash folder.",
        |ui| {
            if !folder.is_on() {
                row(ui, true, "Folder", |ui| {
                    choose = action_button(ui, None, "Choose folder\u{2026}", false).clicked();
                });
                return;
            }
            let path = folder.path().display().to_string();
            row(ui, true, "Folder", |ui| {
                choose = action_button(ui, None, "Change\u{2026}", false).clicked();
                open = action_button(ui, None, "Show", false).clicked();
                ui.add(
                    egui::Label::new(RichText::new(&path).size(12.0).color(text_secondary()))
                        .truncate(),
                );
            });
            row(ui, false, &folder.status(), |ui| {
                stop = action_button(ui, None, "Stop", false)
                    .on_hover_text("The files stay where they are")
                    .clicked();
            });
        },
    );
    if stop {
        app.knowledge_folder.stop();
    }
    if open {
        let _ = std::process::Command::new("explorer")
            .arg(app.knowledge_folder.path())
            .spawn();
    }
    if choose && let Some(dir) = rfd::FileDialog::new().pick_folder() {
        for n in &mut app.knowledge_space.notes {
            n.sync_body_from_blocks();
        }
        let ctx = ui.ctx().clone();
        app.knowledge_folder
            .choose(dir, move || ctx.request_repaint());
    }
}

fn local_card(ui: &mut Ui, app: &mut NoteSysApp) {
    let title_of = |app: &NoteSysApp, id: Uuid| {
        app.library
            .notebooks
            .iter()
            .find(|n| n.id == id)
            .map(|n| n.title.clone())
    };
    // Quick access: pinned first, then recent.
    let pinned: Vec<(Uuid, String)> = app
        .cloud
        .local
        .pins
        .iter()
        .filter_map(|id| title_of(app, *id).map(|t| (*id, t)))
        .collect();
    let recent: Vec<(Uuid, String)> = app
        .cloud
        .local
        .recents
        .iter()
        .filter(|r| !app.cloud.local.is_pinned(r.notebook))
        .filter_map(|r| title_of(app, r.notebook).map(|t| (r.notebook, t)))
        .take(6)
        .collect();
    group(
        ui,
        "On this computer",
        "Pins, recents, watched folders and tags stay on this computer; they are never uploaded.",
        |ui| {
            if pinned.is_empty() && recent.is_empty() {
                row(ui, true, "Pinned and recent notebooks appear here", |_| {});
            }
            let mut first = true;
            for (id, t) in &pinned {
                super::widgets::row_icon(
                    ui,
                    first,
                    Some(super::icons::IconKind::BookmarkFilled),
                    t,
                    |ui| {
                        if action_button(ui, None, "Open", false).clicked() {
                            app.open_notebook_by_id(*id, None);
                            app.overlays_ui.settings_open = false;
                        }
                        if action_button(ui, None, "Unpin", false).clicked() {
                            app.cloud.local.toggle_pin(*id);
                            app.cloud.save_local();
                        }
                    },
                );
                first = false;
            }
            for (id, t) in &recent {
                row(ui, first, t, |ui| {
                    if action_button(ui, None, "Open", false).clicked() {
                        app.open_notebook_by_id(*id, None);
                        app.overlays_ui.settings_open = false;
                    }
                });
                first = false;
            }
        },
    );

    // Watched folders.
    group(
        ui,
        "Watched folders",
        "New .notes and PDF files that appear in these folders are offered for import (or imported automatically).",
        |ui| {
            let folders = app.cloud.local.monitored.clone();
            for (i, m) in folders.iter().enumerate() {
                row(ui, i == 0, &m.path.display().to_string(), |ui| {
                    if action_button(ui, None, "Remove", false).clicked() {
                        app.cloud.local.remove_monitored(&m.path);
                        app.cloud.save_local();
                    }
                    let mut auto = m.auto_import;
                    if switch(ui, &mut auto).changed() {
                        if let Some(x) = app
                            .cloud
                            .local
                            .monitored
                            .iter_mut()
                            .find(|x| x.path == m.path)
                        {
                            x.auto_import = auto;
                        }
                        app.cloud.save_local();
                    }
                    ui.label(RichText::new("Auto-import").size(12.0).color(text_muted()));
                });
            }
            row(ui, folders.is_empty(), "", |ui| {
                if action_button(ui, None, "Add folder\u{2026}", false).clicked()
                    && let Some(p) = rfd::FileDialog::new().pick_folder()
                    && app.cloud.local.add_monitored(&p, true, false)
                {
                    app.cloud.save_local();
                }
                if !folders.is_empty() && action_button(ui, None, "Scan now", false).clicked() {
                    scan_watched(app);
                }
            });
            let found = app.cloud_ui.found_files.clone();
            if !found.is_empty() {
                for p in &found {
                    let name = p.file_name().unwrap_or_default().to_string_lossy();
                    row(ui, false, &name, |ui| value(ui, "New"));
                }
                if row(ui, false, "", |ui| {
                    action_button(ui, None, "Import all", false).clicked()
                }) {
                    for p in found {
                        app.open_file_argument(p);
                    }
                    app.cloud_ui.found_files.clear();
                }
            }
        },
    );

    // Tags.
    group(ui, "Tags", "", |ui| {
        let counts = app.cloud.local.tag_counts();
        if counts.is_empty() {
            row(ui, true, "No tags yet", |_| {});
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.add_space(4.0);
                for (t, n) in &counts {
                    let sel = app.cloud_ui.tag_filter.as_deref() == Some(t.as_str());
                    if ui.selectable_label(sel, format!("{t} ({n})")).clicked() {
                        app.cloud_ui.tag_filter = if sel { None } else { Some(t.clone()) };
                    }
                }
            });
            if let Some(t) = app.cloud_ui.tag_filter.clone() {
                for id in app.cloud.local.with_tags(std::slice::from_ref(&t)) {
                    if let Some(title) = title_of(app, id) {
                        row(ui, false, &title, |ui| {
                            if action_button(ui, None, "Open", false).clicked() {
                                app.open_notebook_by_id(id, None);
                                app.overlays_ui.settings_open = false;
                            }
                        });
                    }
                }
            }
        }
        row(ui, counts.is_empty(), "Tag a notebook", |ui| {
            let names: Vec<(Uuid, String)> = app
                .library
                .notebooks
                .iter()
                .filter(|n| !n.trashed)
                .map(|n| (n.id, n.title.clone()))
                .collect();
            if action_button(ui, None, "Add", false).clicked()
                && let Some(id) = app.cloud_ui.tag_notebook
                && app.cloud.local.add_tag(id, &app.cloud_ui.tag_text)
            {
                app.cloud_ui.tag_text.clear();
                app.cloud.save_local();
            }
            ui.add(
                crate::ui::theme::line_edit(&mut app.cloud_ui.tag_text)
                    .hint_text("tag")
                    .desired_width(110.0),
            );
            let cur = app
                .cloud_ui
                .tag_notebook
                .and_then(|id| {
                    names
                        .iter()
                        .find(|(i, _)| *i == id)
                        .map(|(_, t)| t.as_str())
                })
                .unwrap_or("Choose notebook");
            let nb_items: Vec<(Option<uuid::Uuid>, &str)> = names
                .iter()
                .map(|(id, t)| (Some(*id), t.as_str()))
                .collect();
            super::widgets::dropdown_sized(
                ui,
                "tag_notebook",
                cur,
                &mut app.cloud_ui.tag_notebook,
                &nb_items,
                168.0,
            );
        });
    });
}

/// Look in the watched folders; import at once where asked, otherwise list what was found.
pub fn scan_watched(app: &mut NoteSysApp) {
    let found = app.cloud.local.scan_monitored();
    app.cloud.save_local();
    let (auto, ask): (Vec<_>, Vec<_>) = found.into_iter().partition(|p| {
        app.cloud
            .local
            .monitored
            .iter()
            .any(|m| m.auto_import && p.starts_with(&m.path))
    });
    let n = auto.len();
    for p in auto {
        app.open_file_argument(p);
    }
    if n > 0 {
        app.notify(format!("Imported {n} new file(s) from watched folders"));
    }
    app.cloud_ui.found_files.extend(ask);
}
