//! Calendars of an account, kept the same on both sides.

use super::*;
use crate::cloud::caldav::{self, Account, Login, Step};
use crate::cloud::vault::Vault;

type Slot<T> = Arc<std::sync::Mutex<Option<Result<T, String>>>>;

/// What the services are called, their address, and where a password for apps is made.
const SERVICES: [(&str, &str, &str); 4] = [
    (
        "iCloud",
        "https://caldav.icloud.com",
        "Needs an app-specific password from account.apple.com.",
    ),
    (
        "Fastmail",
        "https://caldav.fastmail.com",
        "Needs an app password from its settings.",
    ),
    (
        "Nextcloud",
        "",
        "The address of your cloud and /remote.php/dav",
    ),
    ("Other", "", "Any server that speaks CalDAV."),
];

#[derive(Clone, Default)]
pub(super) struct Connect {
    service: usize,
    url: String,
    user: String,
    password: zeroize::Zeroizing<String>,
    asking: Option<Slot<Vec<(String, String)>>>,
    found: Vec<(String, String, bool)>,
    error: Option<String>,
}

#[derive(Clone)]
pub(super) struct Running {
    pub(super) calendar: Uuid,
    sent: Vec<KnowledgeEvent>,
    slot: Slot<Vec<Step>>,
}

/// Runs `job` beside the app and leaves its result.
fn beside<T: Send + 'static>(
    ctx: &egui::Context,
    job: impl FnOnce() -> crate::cloud::Result<T> + Send + 'static,
) -> Slot<T> {
    let slot = Slot::<T>::default();
    let (out, ctx) = (slot.clone(), ctx.clone());
    crate::engine::job_pool::JobPool::global().spawn_background(move || {
        let res = job().map_err(|e| match e {
            crate::cloud::CloudError::Auth(_) => {
                crate::i18n::say("The name or the password was not accepted.").to_owned()
            }
            e => e.to_string().chars().take(160).collect(),
        });
        if let Ok(mut s) = out.lock() {
            *s = Some(res);
        }
        ctx.request_repaint();
    });
    slot
}

fn taken<T>(slot: &Slot<T>) -> Option<Result<T, String>> {
    slot.lock().ok()?.take()
}

/// Passwords of calendars have a safe of their own.
fn vault() -> crate::cloud::Result<Vault> {
    Vault::open(&crate::cloud::cloud_dir().join("calendars"))
}

pub(super) fn dialog(ui: &mut Ui, ks: &mut KnowledgeSpace, st: &mut State) {
    let Some(mut c) = st.connect.take() else {
        return;
    };
    if let Some(res) = c.asking.as_ref().and_then(taken) {
        c.asking = None;
        match res {
            Ok(list) => c.found = list.into_iter().map(|(n, u)| (n, u, true)).collect(),
            Err(e) => c.error = Some(crate::i18n::heard(&e).into_owned()),
        }
    }
    let (mut go, mut cancel) = (false, false);
    let modal = surfaces::nsm_modal_dialog(ui.ctx(), Id::unique("cal_connect"), |ui| {
        ui.set_width(384.0);
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.label(
            RichText::new(crate::i18n::say("Connect a calendar account"))
                .font(FontId::new(16.0, semibold_family()))
                .color(text_primary()),
        );
        let say = |ui: &mut Ui, t: &str| {
            ui.label(RichText::new(t).size(13.0).color(text_secondary()));
        };
        if c.found.is_empty() {
            say(
                ui,
                "Changes go both ways: what you add here is on your phone, and the other way round.",
            );
            ui.horizontal(|ui| {
                for (i, (name, url, _)) in SERVICES.iter().enumerate() {
                    let look = if i == c.service {
                        ButtonVariant::Secondary
                    } else {
                        ButtonVariant::Ghost
                    };
                    if nsm::button(
                        ui,
                        format!("cal_srv_{i}"),
                        None,
                        crate::i18n::say(name),
                        look,
                        28.0,
                    )
                    .clicked()
                    {
                        c.service = i;
                        c.url = (*url).to_owned();
                        c.error = None;
                    }
                }
            });
            let (_, fixed, hint) = SERVICES[c.service];
            say(ui, crate::i18n::say(hint));
            if fixed.is_empty() {
                ui.add(field(&mut c.url, "https://", 384.0));
            }
            ui.add(field(&mut c.user, crate::i18n::say("Name or email"), 384.0));
            let f =
                ui.add(field(&mut c.password, crate::i18n::say("Password"), 384.0).password(true));
            go = f.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        } else {
            say(ui, "Which ones do you want to see here?");
            for (name, _, on) in &mut c.found {
                ui.checkbox(on, name.as_str());
            }
        }
        if let Some(e) = &c.error {
            ui.label(RichText::new(e).size(12.0).color(status_danger()));
        }
        ui.add_space(8.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let text = match (&c.asking, c.found.is_empty()) {
                (Some(_), _) => crate::i18n::say("Asking…"),
                (_, true) => crate::i18n::say("Sign in"),
                _ => crate::i18n::say("Add"),
            };
            go |= nsm::button(ui, "cal_con_go", None, text, ButtonVariant::Primary, 32.0).clicked();
            cancel = nsm::button(
                ui,
                "cal_con_no",
                None,
                crate::i18n::say("Cancel"),
                ButtonVariant::Ghost,
                32.0,
            )
            .clicked();
        });
    });
    if cancel || modal.should_close() {
        return;
    }
    if go && c.asking.is_none() {
        c.error = None;
        let user = c.user.trim().to_owned();
        if c.found.is_empty() {
            let url = if c.url.is_empty() {
                SERVICES[c.service].1.to_owned()
            } else {
                c.url.clone()
            };
            if url.is_empty() || user.is_empty() || c.password.is_empty() {
                c.error = Some(
                    crate::i18n::say("The address, the name and the password are needed.")
                        .to_owned(),
                );
            } else {
                let login = Login {
                    user,
                    password: c.password.clone(),
                };
                c.asking = Some(beside(ui.ctx(), move || {
                    caldav::calendars(&*crate::cloud::http::default_client(), &login, &url)
                }));
            }
        } else {
            let first = &c.found[0].1;
            let kept =
                vault().and_then(|mut v| v.set(&caldav::secret_name(first, &user), &c.password));
            if let Err(e) = kept {
                c.error = Some(crate::i18n::fill(
                    "The password could not be kept safely: {e}",
                    &[&e],
                ));
            } else {
                for (name, url, _) in c.found.iter().filter(|f| f.2) {
                    let there =
                        |x: &CalendarCategory| x.account.as_ref().is_some_and(|a| a.url == *url);
                    if ks.categories.iter().any(there) {
                        continue;
                    }
                    ks.categories.push(CalendarCategory {
                        name: name.clone(),
                        tint: CategoryTint::ALL[ks.categories.len() % CategoryTint::ALL.len()],
                        account: Some(Account {
                            url: url.clone(),
                            user: user.clone(),
                            ..Account::default()
                        }),
                        ..CalendarCategory::default()
                    });
                    ks.dirty = true;
                }
                return;
            }
        }
    }
    st.connect = Some(c);
}

/// Own changes go after a moment, those of the server come every five minutes.
pub(super) fn keep_same(ui: &Ui, ks: &mut KnowledgeSpace, st: &mut State, now: Option<Uuid>) {
    let mut done = Vec::new();
    st.running.retain(|r| match taken(&r.slot) {
        Some(res) => {
            done.push((r.calendar, r.sent.clone(), res));
            false
        }
        None => true,
    });
    for (id, sent, res) in done {
        match res {
            Ok(steps) => caldav::apply(ks, id, &sent, steps),
            Err(e) => {
                let Some(c) = ks.categories.iter_mut().find(|c| c.id == id) else {
                    continue;
                };
                c.refreshed_at = Some(Utc::now());
                let Some(a) = &mut c.account else { continue };
                // Without a connection it says so once, and tries again.
                if a.error.as_ref() != Some(&e) {
                    st.say(
                        ui,
                        crate::i18n::fill("{} could not be kept up to date: {e}", &[&c.name, &e]),
                    );
                }
                a.error = Some(e);
            }
        }
    }
    if !ks.categories.iter().any(|c| c.account.is_some()) {
        return;
    }
    let time = ui.input(|i| i.time);
    let look = time - st.looked_at > 4.0 && !ui.input(|i| i.pointer.any_down());
    if look {
        st.looked_at = time;
    } else if now.is_none() {
        return;
    }
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_secs(5));
    let old = Utc::now() - Duration::minutes(5);
    for c in &ks.categories {
        let Some(account) = &c.account else { continue };
        if st.running.iter().any(|r| r.calendar == c.id) {
            continue;
        }
        let due = c.refreshed_at.is_none_or(|t| t < old);
        let own = || ks.events.iter().filter(|e| e.category_id == c.id);
        // After an error only the time counts, or it would ask every few seconds.
        let changed = || {
            let prints: std::collections::HashMap<Uuid, u64> = account
                .items
                .values()
                .flat_map(|i| i.events.iter().zip(&i.prints))
                .filter_map(|(id, p)| id.map(|id| (id, *p)))
                .collect();
            prints.len() != own().count()
                || own().any(|e| prints.get(&e.id) != Some(&caldav::print(e)))
        };
        if !(due || now == Some(c.id) || account.error.is_none() && changed()) {
            continue;
        }
        let (account, id) = (account.clone(), c.id);
        let sent: Vec<KnowledgeEvent> = own().cloned().collect();
        let events = sent.clone();
        let slot = beside(ui.ctx(), move || {
            let vault = vault()?;
            let password = vault
                .get(&caldav::secret_name(&account.url, &account.user))
                .ok_or_else(|| crate::cloud::CloudError::Auth("no password".into()))?;
            let login = Login {
                user: account.user.clone(),
                password: password.to_owned().into(),
            };
            let http = crate::cloud::http::default_client();
            caldav::sync(&*http, &login, &account, id, &events)
        });
        st.running.push(Running {
            calendar: id,
            sent,
            slot,
        });
    }
}
