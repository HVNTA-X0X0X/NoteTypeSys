//! Embeds the NoteTypeSys icon and version metadata into the Windows executable, and records how much
//! work is in this build (lines of Rust, build date) for the splash screen.
use std::path::Path;

fn count_lines(dir: &Path, files: &mut u32) -> u64 {
    let mut total = 0;
    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            total += count_lines(&p, files);
        } else if p.extension().and_then(|x| x.to_str()) == Some("rs") {
            *files += 1;
            total += std::fs::read_to_string(&p)
                .map(|s| s.lines().count() as u64)
                .unwrap_or(0);
        }
    }
    total
}

/// Civil date (y, m, d) for days since 1970-01-01 (Howard Hinnant's algorithm).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Writes `icon_svg(slug)` and the list of slugs from `assets/icons`.
fn list_icons() {
    let var = |name| {
        std::env::var_os(name)
            .map(std::path::PathBuf::from)
            .unwrap_or_default()
    };
    let folder = var("CARGO_MANIFEST_DIR").join("assets/icons");
    println!("cargo:rerun-if-changed={}", folder.display());
    let files = std::fs::read_dir(&folder).into_iter().flatten().flatten();
    let mut paths: Vec<_> = files.map(|f| f.path()).collect();
    paths.retain(|p| p.extension().is_some_and(|e| e == "svg"));
    paths.sort();
    let (mut arms, mut names) = (String::new(), String::new());
    for path in &paths {
        let slug = path.file_stem().unwrap_or_default().to_string_lossy();
        arms += &format!("        {slug:?} => include_str!({path:?}),\n");
        names += &format!("{slug:?}, ");
    }
    let code = format!(
        "pub(super) fn icon_svg(slug: &str) -> Option<&'static str> {{\n    Some(match slug {{\n{arms}        \
         _ => return None,\n    }})\n}}\n#[cfg(test)]\nconst ICONS: &[&str] = &[{names}];\n"
    );
    std::fs::write(var("OUT_DIR").join("icons.rs"), code).expect("the build folder is writable");
}

fn main() {
    list_icons();
    println!("cargo:rerun-if-changed=assets/brand/notesys.ico");
    println!("cargo:rerun-if-changed=assets/brand/notesys.rc");
    println!("cargo:rerun-if-changed=src");
    let mut files = 0;
    let loc = count_lines(Path::new("src"), &mut files);
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (y, m, d) = civil((secs / 86_400) as i64);
    println!("cargo:rustc-env=NOTESYS_LOC={loc}");
    println!("cargo:rustc-env=NOTESYS_FILES={files}");
    println!("cargo:rustc-env=NOTESYS_BUILD_DATE={y:04}-{m:02}-{d:02}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let _ = embed_resource::compile("assets/brand/notesys.rc", embed_resource::NONE)
            .manifest_optional();
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
            println!("cargo:rustc-link-arg=/STACK:16777216");
        }
    }
}
