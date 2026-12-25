//! Native Windows OS Integration:
//! - `notesys://open/<notebook_id>/page/<n>` URI protocol parser & HKCU registry installer
//! - `.notesysnote` file-type icon/open association + Taskbar Jump List shortcut generator

use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoteSysUriTarget {
    OpenNotebook {
        notebook_id: Uuid,
        page_1based: Option<usize>,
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
                })
        }
        ["open", id_str, "page", page_str] => {
            let notebook_id = Uuid::parse_str(id_str).ok()?;
            let page_1based = page_str.parse::<usize>().ok();
            Some(NoteSysUriTarget::OpenNotebook {
                notebook_id,
                page_1based,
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
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let path = wide(&format!("Software\\Classes\\{key}"));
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

/// Let links and `.notesysnote` files open this app, for the current user.
pub fn register_windows_uri_and_file_assoc() -> Result<(), String> {
    register_links()?;
    set_class(".notesysnote", None, "NoteTypeSys.Notebook")?;
    set_class("NoteTypeSys.Notebook", None, "NoteTypeSys notebook")?;
    let command = "NoteTypeSys.Notebook\\shell\\open\\command";
    set_class(command, None, &start_command()?)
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
                page_1based: Some(7)
            })
        );
        assert_eq!(
            parse_notesys_uri("notesys://snip"),
            Some(NoteSysUriTarget::GlobalSnip)
        );
    }
}
