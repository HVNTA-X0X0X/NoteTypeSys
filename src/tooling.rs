//! Pure-Rust workspace utilities replacing legacy shell/Python scripts
//! (`--set-registrations`, `--make-demo`).

use std::path::{Path, PathBuf};
use std::process::Command;

use regex::Regex;

/// CLI dispatcher for developer/build-time tooling flags. Returns `Some(exit_code)` when handled.
pub fn try_run_cli(args: &[String]) -> Option<i32> {
    let first = args.first()?.as_str();
    match first {
        "--set-registrations" => Some(cmd_set_registrations(&args[1..])),
        "--make-demo" => Some(cmd_make_demo(&args[1..])),
        _ => None,
    }
}

fn cached_regex(
    slot: &'static std::sync::OnceLock<Option<Regex>>,
    pattern: &str,
) -> Option<&'static Regex> {
    slot.get_or_init(|| Regex::new(pattern).ok()).as_ref()
}

// ============================================================================
// --set-registrations (replaces tools/set_registrations.py)
// ============================================================================

pub fn validate_registrations(doc: &serde_json::Value) -> Vec<String> {
    let mut problems = Vec::new();
    static GUID_RE: std::sync::OnceLock<Option<Regex>> = std::sync::OnceLock::new();
    let Some(guid_re) = cached_regex(
        &GUID_RE,
        r"^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$",
    ) else {
        return problems;
    };

    if let Some(g) = doc.get("google") {
        let gid = g
            .get("client_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if !gid.is_empty()
            && !(gid.ends_with(".apps.googleusercontent.com")
                && gid.len() > 40
                && !gid.contains(' '))
        {
            problems.push(
                "google.client_id should look like 1234567890-abc...xyz.apps.googleusercontent.com"
                    .into(),
            );
        }
        let sec = g
            .get("client_secret")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if !gid.is_empty() && !sec.is_empty() && sec.len() < 10 {
            problems.push("google.client_secret looks too short".into());
        }
    }
    if let Some(ms) = doc
        .get("microsoft")
        .and_then(|m| m.get("client_id"))
        .and_then(|v| v.as_str())
    {
        let ms = ms.trim();
        if !ms.is_empty() && !guid_re.is_match(ms) {
            problems.push("microsoft.client_id should be a GUID".into());
        }
    }
    if let Some(ck) = doc.get("cloudkit") {
        let cont = ck
            .get("container")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let tok = ck
            .get("api_token")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if !cont.is_empty() && !tok.is_empty() {
            if !cont.starts_with("iCloud.") {
                problems
                    .push("cloudkit.container should look like iCloud.com.yourname.notesys".into());
            }
            if tok.len() < 32 {
                problems.push("cloudkit.api_token looks too short".into());
            }
            let env = ck
                .get("environment")
                .and_then(|v| v.as_str())
                .unwrap_or("production");
            if env != "production" && env != "development" {
                problems.push("cloudkit.environment must be production or development".into());
            }
        }
    }
    problems
}

fn cmd_set_registrations(args: &[String]) -> i32 {
    let path = Path::new("assets/cloud/clients.json");
    let Ok(text) = std::fs::read_to_string(path) else {
        eprintln!("could not read {}", path.display());
        return 1;
    };
    let Ok(mut doc) = serde_json::from_str::<serde_json::Value>(&text) else {
        eprintln!("invalid JSON in {}", path.display());
        return 1;
    };

    let mut check_only = false;
    let mut i = 0usize;
    while i < args.len() {
        let flag = args[i].as_str();
        if flag == "--check" {
            check_only = true;
            i += 1;
            continue;
        }
        let Some(val) = args.get(i + 1) else {
            eprintln!("missing value for {flag}");
            return 2;
        };
        let target = match flag {
            "--google-id" => Some(("google", "client_id")),
            "--google-secret" => Some(("google", "client_secret")),
            "--microsoft-id" => Some(("microsoft", "client_id")),
            "--cloudkit-container" => Some(("cloudkit", "container")),
            "--cloudkit-token" => Some(("cloudkit", "api_token")),
            "--cloudkit-environment" => Some(("cloudkit", "environment")),
            _ => None,
        };
        if let Some((sect, key)) = target
            && let Some(obj) = doc.as_object_mut()
        {
            let entry = obj.entry(sect).or_insert_with(|| serde_json::json!({}));
            if let Some(sub) = entry.as_object_mut() {
                sub.insert(
                    key.into(),
                    serde_json::Value::String(val.trim().to_string()),
                );
            }
        }
        i += 2;
    }

    let problems = validate_registrations(&doc);
    if !problems.is_empty() {
        for p in problems {
            eprintln!("problem: {p}");
        }
        return 1;
    }
    if !check_only
        && let Ok(pretty) = serde_json::to_string_pretty(&doc)
        && let Err(e) = std::fs::write(path, format!("{pretty}\n"))
    {
        eprintln!("write failed: {e}");
        return 1;
    }
    println!("clients.json valid");
    0
}

// ============================================================================
// --make-demo
// ============================================================================

fn cmd_make_demo(args: &[String]) -> i32 {
    let Some(story) = args.first() else {
        eprintln!("usage: notesys --make-demo <tools|cloud|splash> [outdir]");
        return 2;
    };
    let out_dir = args
        .get(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(format!("demo-{story}")));
    if let Err(e) = std::fs::create_dir_all(&out_dir) {
        eprintln!("failed creating {}: {e}", out_dir.display());
        return 1;
    }
    let temp_data = match tempfile::tempdir() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("tempdir error: {e}");
            return 1;
        }
    };
    let bin = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("target/release/notesys"));
    let size = std::env::var("DEMO_SIZE").unwrap_or_else(|_| "1280x800".into());
    let theme = std::env::var("DEMO_THEME").unwrap_or_else(|_| "light".into());

    let status = Command::new(bin)
        .env("NOTESYS_DEMO", story)
        .env("NOTESYS_DEMO_OUT", &out_dir)
        .env("NOTESYS_DEMO_SIZE", &size)
        .env("NOTESYS_DEMO_THEME", &theme)
        .env("NOTESYS_DATA_DIR", temp_data.path())
        .status();
    let code = match status {
        Ok(s) => s.code().unwrap_or(1),
        Err(e) => {
            eprintln!("failed running demo capture: {e}");
            return 1;
        }
    };

    let frames_txt = out_dir.join("frames.txt");
    if !frames_txt.is_file() {
        eprintln!("no frames were recorded in {}", frames_txt.display());
        return 1;
    }
    let mp4_path = out_dir.join(format!("{story}.mp4"));
    let done = |r: std::io::Result<std::process::ExitStatus>| r.is_ok_and(|s| s.success());
    let mp4 = Command::new("ffmpeg")
        .args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "concat",
            "-safe",
            "0",
            "-i",
        ])
        .arg(&frames_txt)
        .args(["-vf", "fps=30,format=yuv420p", "-movflags", "+faststart"])
        .arg(&mp4_path)
        .status();

    let gif_path = out_dir.join(format!("{story}.gif"));
    let gif = Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-f", "concat", "-safe", "0", "-i"])
        .arg(&frames_txt)
        .args([
            "-vf",
            "fps=15,scale=min(960\\,iw):-2:flags=lanczos,split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=4",
        ])
        .arg(&gif_path)
        .status();

    if !(done(mp4) && done(gif)) {
        eprintln!(
            "ffmpeg could not make the film. The pictures are in {}",
            out_dir.display()
        );
        return 1;
    }
    println!(
        "wrote {} and {} (demo exit: {code})",
        mp4_path.display(),
        gif_path.display()
    );
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_registrations_rejects_bad_guid() {
        let bad = serde_json::json!({
            "google": { "client_id": "short", "client_secret": "123" },
            "microsoft": { "client_id": "not-a-guid" }
        });
        let errs = validate_registrations(&bad);
        assert_eq!(errs.len(), 3, "{errs:?}");
    }
}
