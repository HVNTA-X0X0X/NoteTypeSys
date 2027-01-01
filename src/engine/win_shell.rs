//! Native Windows OS Integration:
//! - `notesys://open/<notebook_id>/page/<n>` URI protocol parser & HKCU registry installer
//! - `.notesysnote` and `.notes` file-type icon/open association + Taskbar Jump List shortcut generator

use uuid::Uuid;

/// A place inside a notebook.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Spot {
    /// Millimetres from the top of the page.
    Height(f32),
    Sound {
        clip: Uuid,
        ms: u64,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum NoteSysUriTarget {
    OpenNotebook {
        notebook_id: Uuid,
        page_1based: Option<usize>,
        spot: Option<Spot>,
    },
    QuickNote,
    Scratchpad,
    GlobalSnip,
    KnowledgeNote {
        title: String,
    },
    KnowledgePage {
        page: Uuid,
        block: Option<Uuid>,
    },
    Today,
    /// Offer to save this web page.
    Clip {
        url: String,
    },
}

/// Parse a `notesys://...` deep link into a structured navigation target.
pub fn parse_notesys_uri(raw: &str) -> Option<NoteSysUriTarget> {
    let url = url::Url::parse(raw.trim()).ok()?;
    if url.scheme() != "notesys" {
        return None;
    }
    let rest = &url[url::Position::BeforeHost..url::Position::AfterPath];
    let id = |s: &str| Uuid::parse_str(s).ok();
    let asked = |key: &str| {
        let found = url.query_pairs().find(|(k, _)| k == key);
        found.map(|(_, v)| v.into_owned())
    };
    let height = || asked("y")?.parse::<f32>().ok().filter(|y| y.is_finite());
    let spot = match asked("clip").as_deref().and_then(id) {
        Some(clip) => Some(Spot::Sound {
            clip,
            ms: asked("t").and_then(|t| t.parse().ok()).unwrap_or(0),
        }),
        None => height().map(Spot::Height),
    };
    let parts: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
    match parts.as_slice() {
        ["quicknote"] => Some(NoteSysUriTarget::QuickNote),
        ["scratchpad"] => Some(NoteSysUriTarget::Scratchpad),
        ["snip"] => Some(NoteSysUriTarget::GlobalSnip),
        ["knowledge", title, ..] => Some(NoteSysUriTarget::KnowledgeNote {
            title: url::form_urlencoded::parse(title.replace('+', "%2B").as_bytes())
                .next()
                .map(|(t, _)| t.into_owned())
                .unwrap_or_default(),
        }),
        ["page", page] => Some(NoteSysUriTarget::KnowledgePage {
            page: id(page)?,
            block: None,
        }),
        ["page", page, "block", block] => Some(NoteSysUriTarget::KnowledgePage {
            page: id(page)?,
            block: id(block),
        }),
        ["today"] => Some(NoteSysUriTarget::Today),
        ["clip"] => {
            let (_, url) = url.query_pairs().find(|(k, _)| k == "url")?;
            Some(NoteSysUriTarget::Clip {
                url: super::web_address::web_address(&url)?,
            })
        }
        ["open", id_str] => {
            Uuid::parse_str(id_str)
                .ok()
                .map(|notebook_id| NoteSysUriTarget::OpenNotebook {
                    notebook_id,
                    page_1based: None,
                    spot,
                })
        }
        ["open", id_str, "page", page_str] => {
            let notebook_id = Uuid::parse_str(id_str).ok()?;
            let page_1based = page_str.parse::<usize>().ok();
            Some(NoteSysUriTarget::OpenNotebook {
                notebook_id,
                page_1based,
                spot,
            })
        }
        _ => None,
    }
}

/// Format a copyable `notesys://` deep link for any notebook and 1-based page number.
pub fn build_page_uri(notebook_id: Uuid, page_1based: usize) -> String {
    format!("notesys://open/{notebook_id}/page/{}", page_1based.max(1))
}

/// A link to a page of Knowledge, or to a paragraph in it.
pub fn knowledge_uri(page: Uuid, block: Option<Uuid>) -> String {
    match block {
        Some(b) => format!("notesys://page/{page}/block/{b}"),
        None => format!("notesys://page/{page}"),
    }
}

/// Set the unnamed value (or `name`) of a key under the user's own classes.
fn set_class(key: &str, name: Option<&str>, value: &str) -> Result<(), String> {
    set_user(&format!("Software\\Classes\\{key}"), name, value)
}

#[cfg(windows)]
fn set_user(path: &str, name: Option<&str>, value: &str) -> Result<(), String> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let path = wide(path);
    let name = name.map(wide);
    let data = wide(value);
    // SAFETY: all strings end with a zero and live until the call returns; the size is in bytes.
    let code = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            path.as_ptr(),
            name.as_ref().map_or(std::ptr::null(), |n| n.as_ptr()),
            REG_SZ,
            data.as_ptr().cast(),
            (data.len() * 2) as u32,
        )
    };
    match code {
        0 => Ok(()),
        c => Err(std::io::Error::from_raw_os_error(c as i32).to_string()),
    }
}

fn start_command() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(format!("\"{}\" \"%1\"", exe.display()))
}

/// Let `notesys://` links open this app, for the current user.
pub fn register_links() -> Result<(), String> {
    set_class("notesys", None, "URL:NoteTypeSys")?;
    set_class("notesys", Some("URL Protocol"), "")?;
    set_class("notesys\\shell\\open\\command", None, &start_command()?)
}

/// Notebook file extensions associated with NoteTypeSys.
pub const NOTEBOOK_EXTENSIONS: &[&str] = &[".notesysnote", ".notes"];
/// Registry keys under `Software\Classes` that receive Explorer thumbnail and preview handlers.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
const PREVIEW_CLASS_KEYS: &[&str] = &[".notesysnote", ".notes", "NoteTypeSys.Notebook"];

/// Let links and `.notesysnote` / `.notes` files open this app, for the current user.
pub fn register_windows_uri_and_file_assoc() -> Result<(), String> {
    register_links()?;
    for ext in NOTEBOOK_EXTENSIONS {
        set_class(ext, None, "NoteTypeSys.Notebook")?;
    }
    set_class("NoteTypeSys.Notebook", None, "NoteTypeSys notebook")?;
    let command = "NoteTypeSys.Notebook\\shell\\open\\command";
    set_class(command, None, &start_command()?)
}

/// What shows notebooks in the File Explorer, next to the app.
#[cfg_attr(test, allow(dead_code))]
pub const PREVIEWER: &str = "NoteTypeSysPreview.dll";
/// The same as in `crates/notesys-shell/src/lib.rs`.
#[cfg_attr(test, allow(dead_code))]
const PICTURE: &str = "{6B1F3F0A-5B2C-4E0E-9A53-3C1D7E80A701}";
#[cfg_attr(test, allow(dead_code))]
const PANE: &str = "{6B1F3F0A-5B2C-4E0E-9A53-3C1D7E80A702}";

#[cfg_attr(test, allow(dead_code))]
#[cfg(windows)]
fn class_value(key: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let path = wide(&format!("Software\\Classes\\{key}"));
    let (mut text, mut size) = ([0u16; 1024], 2048);
    // SAFETY: The path ends in zero, and `size` is the room in `text` in bytes.
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            path.as_ptr(),
            std::ptr::null(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            text.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let end = text.iter().position(|c| *c == 0)?;
    (code == 0).then(|| String::from_utf16_lossy(&text[..end]))
}

/// Lets the File Explorer show notebooks: small pictures, and pages in the preview pane. For the
/// current user, so it needs no administrator, and it works for the standalone app too. Does
/// nothing if everything is in place already.
#[cfg_attr(test, allow(dead_code))]
#[cfg(windows)]
pub fn register_previews() -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dll = exe.with_file_name(PREVIEWER);
    let server = |class: &str| format!("CLSID\\{class}\\InprocServer32");
    let here = dll.display().to_string();
    let preview_ready = class_value(&server(PANE)).as_ref() == Some(&here)
        && PREVIEW_CLASS_KEYS.iter().all(|key| {
            class_value(&format!(
                "{key}\\shellex\\{{8895b1c6-b41f-4c1c-a562-0d564250836f}}"
            ))
            .is_some()
        });
    if !dll.is_file() || preview_ready {
        return Ok(());
    }
    for (class, name) in [(PICTURE, "pictures"), (PANE, "preview")] {
        let about = format!("NoteTypeSys {name}");
        set_class(&format!("CLSID\\{class}"), None, &about)?;
        set_class(&server(class), None, &here)?;
        set_class(&server(class), Some("ThreadingModel"), "Apartment")?;
    }
    // The process of Windows in which previews run.
    let host = "{6d2b5079-2f0b-48dd-ab7f-97cec514d30b}";
    set_class(&format!("CLSID\\{PANE}"), Some("AppID"), host)?;
    for key in PREVIEW_CLASS_KEYS {
        let shown = |what: &str| format!("{key}\\shellex\\{what}");
        set_class(
            &shown("{e357fccd-a995-4576-b01f-234630154e96}"),
            None,
            PICTURE,
        )?;
        set_class(&shown("{8895b1c6-b41f-4c1c-a562-0d564250836f}"), None, PANE)?;
    }
    if NOTEBOOK_EXTENSIONS
        .iter()
        .any(|ext| class_value(ext).is_none())
    {
        register_windows_uri_and_file_assoc()?;
    }
    set_user(
        "Software\\Microsoft\\Windows\\CurrentVersion\\PreviewHandlers",
        Some(PANE),
        "NoteTypeSys preview",
    )?;
    // SAFETY: This event takes no items.
    unsafe {
        SHChangeNotify(
            SHCNE_ASSOCCHANGED as i32,
            SHCNF_IDLIST,
            std::ptr::null(),
            std::ptr::null(),
        );
    }
    Ok(())
}

/// Generate a Windows Taskbar Jump-List / Quick-Action shortcut helper script.
pub fn generate_jump_list_script() -> String {
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "NoteTypeSys.exe".to_owned());
    format!(
        "# NoteTypeSys Quick-Launch Jump Shortcuts\n\
         # QuickNote:  \"{exe}\" notesys://quicknote\n\
         # Scratchpad: \"{exe}\" notesys://scratchpad\n\
         # Math Snip:  \"{exe}\" notesys://snip\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_into_knowledge_are_read() {
        let (page, block) = (Uuid::new_v4(), Uuid::new_v4());
        for b in [None, Some(block)] {
            assert_eq!(
                parse_notesys_uri(&knowledge_uri(page, b)),
                Some(NoteSysUriTarget::KnowledgePage { page, block: b })
            );
        }
        let clip = |u: &str| parse_notesys_uri(u);
        assert_eq!(
            clip("notesys://clip?url=https%3A%2F%2Fa.b%2Fc%3Fd%3De"),
            Some(NoteSysUriTarget::Clip {
                url: "https://a.b/c?d=e".into()
            })
        );
        assert_eq!(clip("notesys://clip/?url=file%3A%2F%2F%2Fc%3A%2Fx"), None);
        assert_eq!(
            clip("notesys://knowledge/Caf%C3%A9%20au%20lait"),
            Some(NoteSysUriTarget::KnowledgeNote {
                title: "Café au lait".into()
            })
        );
        assert_eq!(clip("https://page/x"), None);
    }

    #[test]
    fn roundtrips_notesys_page_uri() {
        let id = Uuid::new_v4();
        let uri = build_page_uri(id, 7);
        assert_eq!(
            parse_notesys_uri(&uri),
            Some(NoteSysUriTarget::OpenNotebook {
                notebook_id: id,
                page_1based: Some(7),
                spot: None
            })
        );
        let spot = |more: &str| match parse_notesys_uri(&format!("{uri}{more}")) {
            Some(NoteSysUriTarget::OpenNotebook { spot, .. }) => spot,
            _ => None,
        };
        assert_eq!(spot("?y=120.5"), Some(Spot::Height(120.5)));
        assert_eq!(spot("?y=nan"), None);
        let clip = Uuid::new_v4();
        let wanted = Spot::Sound { clip, ms: 61_000 };
        assert_eq!(spot(&format!("?clip={clip}&t=61000")), Some(wanted));
        assert_eq!(
            parse_notesys_uri("notesys://snip"),
            Some(NoteSysUriTarget::GlobalSnip)
        );
    }

    #[test]
    fn preview_and_file_assoc_extensions_include_notesysnote_and_notes() {
        assert!(NOTEBOOK_EXTENSIONS.contains(&".notesysnote"));
        assert!(NOTEBOOK_EXTENSIONS.contains(&".notes"));
        for ext in NOTEBOOK_EXTENSIONS {
            assert!(PREVIEW_CLASS_KEYS.contains(ext));
        }
        assert!(PREVIEW_CLASS_KEYS.contains(&"NoteTypeSys.Notebook"));
    }
}

#[cfg(not(windows))]
fn set_user(_: &str, _: Option<&str>, _: &str) -> Result<(), String> {
    Err("Windows registry integration is unavailable on this platform".into())
}

#[cfg(not(windows))]
pub fn register_previews() -> Result<(), String> {
    Err("Windows Explorer previews are unavailable on this platform".into())
}
