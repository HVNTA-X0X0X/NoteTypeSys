use super::super::http::{
    PlainClient,
    testserver::{Seen, Server},
};
use super::super::oauth::{OAuthApp, Token, google_spec, microsoft_spec, now_secs};
use super::super::vault::Vault;
use super::*;

fn session(spec: super::super::oauth::ProviderSpec, dir: &Path) -> Arc<Session> {
    let vault = Arc::new(Mutex::new(Vault::open(dir).unwrap()));
    let s = Session::new(
        spec,
        OAuthApp {
            client_id: "c".into(),
            client_secret: None,
        },
        Arc::new(PlainClient),
        vault,
    );
    s.store(Token {
        access_token: "TOK".into(),
        refresh_token: None,
        expires_at: now_secs() + 3600,
    })
    .unwrap();
    Arc::new(s)
}

fn json_resp(v: Value) -> (u16, Vec<(String, String)>, Vec<u8>) {
    (
        200,
        vec![("Content-Type".into(), "application/json".into())],
        serde_json::to_vec(&v).unwrap(),
    )
}

// ---- Google Drive

#[test]
fn drive_lists_downloads_uploads_and_shares() {
    let srv = Server::start(|r: &Seen| {
        let p = r.path.as_str();
        if p.starts_with("/drive/v3/files?q=name%3D") {
            json_resp(json!({"files": [{"id": "F1"}]}))
        } else if p.starts_with("/drive/v3/files?q=%27F1%27") {
            json_resp(json!({"files": [
                {"id": "a", "name": "Maths.notes", "size": "1234", "modifiedTime": "2026-11-01T10:00:00Z", "md5Checksum": "m1"},
                {"id": "b", "name": "readme.txt", "size": "5", "modifiedTime": "2026-11-01T10:00:00Z", "md5Checksum": "m2"}]}))
        } else if p.starts_with("/drive/v3/files/a?alt=media") {
            (200, vec![], b"NOTES-BYTES".to_vec())
        } else if p.starts_with("/upload/drive/v3/files?uploadType=multipart") {
            json_resp(
                json!({"id": "new", "name": "Fresh.notes", "size": "3", "modifiedTime": "2026-11-02T10:00:00Z", "md5Checksum": "m9"}),
            )
        } else if p.starts_with("/drive/v3/files/a/permissions") {
            json_resp(json!({"id": "perm"}))
        } else if p.starts_with("/drive/v3/files/a?fields=webViewLink") {
            json_resp(json!({"webViewLink": "https://drive.google.com/file/d/a/view"}))
        } else if p.starts_with("/drive/v3/files/a?fields=id") {
            json_resp(
                json!({"id": "a", "name": "Maths.notes", "size": "1234", "modifiedTime": "2026-11-01T10:00:00Z", "md5Checksum": "CHANGED"}),
            )
        } else {
            (404, vec![], vec![])
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let d = GoogleDrive::with_base(
        session(google_spec(), dir.path()),
        Arc::new(PlainClient),
        &srv.base,
    );
    let files = d.list().unwrap();
    assert_eq!(files.len(), 1, "only .notes files are listed: {files:?}");
    assert_eq!(
        (files[0].name.as_str(), files[0].size, files[0].rev.as_str()),
        ("Maths.notes", 1234, "m1")
    );
    assert_eq!(d.download(&files[0]).unwrap(), b"NOTES-BYTES");
    let up = d.upload("Fresh.notes", b"abc", None).unwrap();
    assert_eq!(up.id, "new");
    let seen = srv.requests();
    let post = seen
        .iter()
        .find(|r| r.path.contains("uploadType=multipart"))
        .unwrap();
    assert!(
        post.header("content-type")
            .unwrap()
            .starts_with("multipart/related; boundary=")
    );
    let body = String::from_utf8_lossy(&post.body).into_owned();
    assert!(
        body.contains("\"name\":\"Fresh.notes\"")
            && body.contains("\"parents\":[\"F1\"]")
            && body.contains("abc"),
        "{body}"
    );
    assert_eq!(post.header("authorization"), Some("Bearer TOK"));
    assert_eq!(
        d.share_link(&files[0]).unwrap(),
        "https://drive.google.com/file/d/a/view"
    );
    // The cloud copy changed since we looked: the update is refused instead of overwriting it.
    assert_eq!(
        d.upload("Maths.notes", b"mine", Some(&files[0]))
            .unwrap_err(),
        CloudError::Conflict
    );
}

#[test]
fn drive_creates_the_folder_on_first_upload() {
    let srv = Server::start(|r: &Seen| {
        if r.method == "GET" {
            json_resp(json!({"files": []}))
        } else if r.path.starts_with("/drive/v3/files?fields=id") {
            json_resp(json!({"id": "FOLD"}))
        } else {
            json_resp(
                json!({"id": "n", "name": "A.notes", "size": "1", "modifiedTime": "2026-11-02T10:00:00Z", "md5Checksum": "m"}),
            )
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let d = GoogleDrive::with_base(
        session(google_spec(), dir.path()),
        Arc::new(PlainClient),
        &srv.base,
    );
    assert!(d.list().unwrap().is_empty());
    d.upload("A.notes", b"x", None).unwrap();
    assert!(
        srv.requests().iter().any(|r| r.method == "POST"
            && String::from_utf8_lossy(&r.body).contains("google-apps.folder"))
    );
}

// ---- OneDrive

#[test]
fn onedrive_lists_uploads_with_if_match_and_makes_links() {
    let srv = Server::start(|r: &Seen| {
        let p = r.path.as_str();
        if p.starts_with("/me/drive/root:/NoteTypeSys:/children") {
            json_resp(json!({"value": [
                {"id": "i1", "name": "Plan.notes", "size": 99, "lastModifiedDateTime": "2026-11-03T08:00:00Z", "eTag": "\"{E1},2\""},
                {"id": "d1", "name": "sub", "size": 0, "folder": {}, "eTag": "x"}]}))
        } else if r.method == "PUT"
            && p.starts_with("/me/drive/root:/NoteTypeSys/My%20Plan.notes:/content")
        {
            if r.header("if-match") == Some("\"{E1},2\"") {
                json_resp(
                    json!({"id": "i1", "name": "My Plan.notes", "size": 4, "lastModifiedDateTime": "2026-11-03T09:00:00Z", "eTag": "\"{E2},3\""}),
                )
            } else {
                (412, vec![], vec![])
            }
        } else if p.starts_with("/me/drive/items/i1/createLink") {
            if String::from_utf8_lossy(&r.body).contains("anonymous") {
                (403, vec![], vec![])
            } else {
                json_resp(json!({"link": {"webUrl": "https://1drv.ms/u/s!abc"}}))
            }
        } else if p == "/me/drive/items/i1" && r.method == "GET" {
            json_resp(json!({"id": "i1"}))
        } else if p.starts_with("/me/drive/items/i1/content") {
            (200, vec![], b"DL".to_vec())
        } else {
            (404, vec![], vec![])
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let d = OneDrive::with_base(
        session(microsoft_spec(), dir.path()),
        Arc::new(PlainClient),
        &srv.base,
    );
    let files = d.list().unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].rev, "\"{E1},2\"");
    assert_eq!(d.download(&files[0]).unwrap(), b"DL");
    let up = d.upload("My Plan.notes", b"data", Some(&files[0])).unwrap();
    assert_eq!(up.rev, "\"{E2},3\"");
    // Someone else changed it: Graph answers 412 and that becomes a Conflict.
    let stale = RemoteFile {
        rev: "old".into(),
        ..files[0].clone()
    };
    assert_eq!(
        d.upload("My Plan.notes", b"data", Some(&stale))
            .unwrap_err(),
        CloudError::Conflict
    );
    assert_eq!(
        d.share_link(&files[0]).unwrap(),
        "https://1drv.ms/u/s!abc",
        "falls back to an organisation link when anonymous is refused"
    );
}

#[test]
fn onedrive_with_nothing_uploaded_yet_is_empty_and_big_files_use_sessions() {
    let srv = Server::start(|r: &Seen| {
        let p = r.path.as_str();
        if p.contains("/children") {
            (404, vec![], vec![])
        } else if p.contains("createUploadSession") {
            let me = r.header("host").unwrap_or("").to_string();
            json_resp(json!({"uploadUrl": format!("http://{me}/upload/xyz")}))
        } else if p == "/upload/xyz" {
            let range = r.header("content-range").unwrap_or("").to_string();
            if range.ends_with(&format!("-{}/{}", 4_300_000 - 1, 4_300_000)) {
                json_resp(
                    json!({"id": "big", "name": "Big.notes", "size": 4_300_000u64, "lastModifiedDateTime": "2026-11-03T09:00:00Z", "eTag": "\"b\""}),
                )
            } else {
                (202, vec![], b"{}".to_vec())
            }
        } else {
            (500, vec![], vec![])
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let d = OneDrive::with_base(
        session(microsoft_spec(), dir.path()),
        Arc::new(PlainClient),
        &srv.base,
    );
    assert!(d.list().unwrap().is_empty());
    let big = vec![7u8; 4_300_000];
    let f = d.upload("Big.notes", &big, None).unwrap();
    assert_eq!(f.id, "big");
    let chunks: Vec<_> = srv
        .requests()
        .into_iter()
        .filter(|r| r.path == "/upload/xyz")
        .collect();
    assert_eq!(
        chunks.len(),
        2,
        "4.3 MB goes in two chunks of at most 3.2768 MB"
    );
    assert!(
        chunks.iter().all(|c| c.header("authorization").is_none()),
        "the pre-authorised address must not get the token"
    );
    assert_eq!(
        chunks[0].header("content-range"),
        Some("bytes 0-3276799/4300000")
    );
}

// ---- WebDAV

fn dav_multistatus(entries: &[(&str, bool, u64, &str)]) -> String {
    let mut s = String::from(r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:">"#);
    for (href, coll, size, etag) in entries {
        s.push_str(&format!("<d:response><d:href>{href}</d:href><d:propstat><d:prop><d:getlastmodified>Tue, 03 Nov 2026 08:00:00 GMT</d:getlastmodified><d:getcontentlength>{size}</d:getcontentlength><d:getetag>\"{etag}\"</d:getetag><d:resourcetype>{}</d:resourcetype></d:prop></d:propstat></d:response>", if *coll { "<d:collection/>" } else { "" }));
    }
    s + "</d:multistatus>"
}

#[test]
fn drive_and_onedrive_cache_list_with_etag_304() {
    let srv = Server::start(|r: &Seen| {
        let p = r.path.as_str();
        if p.starts_with("/drive/v3/files?q=name%3D") {
            json_resp(json!({"files": [{"id": "F1"}]}))
        } else if p.starts_with("/drive/v3/files?q=%27F1%27") {
            if r.header("if-none-match") == Some("\"gd-v1\"") {
                (304, vec![], vec![])
            } else {
                (200, vec![("Content-Type".into(), "application/json".into()), ("ETag".into(), "\"gd-v1\"".into())], serde_json::to_vec(&json!({"files": [{"id": "a", "name": "Cached.notes", "size": "42", "modifiedTime": "2026-11-01T10:00:00Z", "md5Checksum": "m1"}]})).unwrap())
            }
        } else if p.starts_with("/me/drive/root:") {
            if r.header("if-none-match") == Some("\"od-v1\"") {
                (304, vec![], vec![])
            } else {
                (200, vec![("Content-Type".into(), "application/json".into()), ("ETag".into(), "\"od-v1\"".into())], serde_json::to_vec(&json!({"value": [{"id": "1", "name": "One.notes", "size": 99, "lastModifiedDateTime": "2026-11-01T10:00:00Z", "eTag": "e1"}]})).unwrap())
            }
        } else {
            (404, vec![], vec![])
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let gd = GoogleDrive::with_base(
        session(google_spec(), dir.path()),
        Arc::new(PlainClient),
        &srv.base,
    );
    let first = gd.list().unwrap();
    let second = gd.list().unwrap();
    assert_eq!(first, second);
    assert_eq!(first[0].name, "Cached.notes");

    let od = OneDrive::with_base(
        session(microsoft_spec(), dir.path()),
        Arc::new(PlainClient),
        &srv.base,
    );
    let od1 = od.list().unwrap();
    let od2 = od.list().unwrap();
    assert_eq!(od1, od2);
    assert_eq!(od1[0].name, "One.notes");
    assert!(
        srv.requests()
            .iter()
            .any(|r| r.header("if-none-match") == Some("\"gd-v1\""))
    );
    assert!(
        srv.requests()
            .iter()
            .any(|r| r.header("if-none-match") == Some("\"od-v1\""))
    );
}

#[test]
fn webdav_logs_in_with_email_and_password_and_lists_files() {
    let srv = Server::start(|r: &Seen| {
        let ok = r.header("authorization") == Some("Basic bWVAZXhhbXBsZS5jb206cGE1NQ==");
        if !ok {
            return (401, vec![], vec![]);
        }
        match (r.method.as_str(), r.path.as_str()) {
            ("PROPFIND", "/dav/") => (
                207,
                vec![],
                dav_multistatus(&[("/dav/", true, 0, "r")]).into_bytes(),
            ),
            ("PROPFIND", "/dav/NoteTypeSys/") => (
                207,
                vec![],
                dav_multistatus(&[
                    ("/dav/NoteTypeSys/", true, 0, "c"),
                    ("/dav/NoteTypeSys/My%20Notes.notes", false, 321, "e1"),
                    ("/dav/NoteTypeSys/x.txt", false, 1, "e2"),
                ])
                .into_bytes(),
            ),
            ("GET", "/dav/NoteTypeSys/My%20Notes.notes") => (200, vec![], b"BYTES".to_vec()),
            _ => (404, vec![], vec![]),
        }
    });
    let ok = WebDav::new(
        Arc::new(PlainClient),
        &format!("{}/dav", srv.base),
        "me@example.com",
        "pa55",
    );
    ok.verify().unwrap();
    let files = ok.list().unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(
        (files[0].name.as_str(), files[0].size, files[0].rev.as_str()),
        ("My Notes.notes", 321, "e1")
    );
    assert_eq!(files[0].modified.to_rfc3339(), "2026-11-03T08:00:00+00:00");
    assert_eq!(ok.download(&files[0]).unwrap(), b"BYTES");
    let bad = WebDav::new(
        Arc::new(PlainClient),
        &format!("{}/dav", srv.base),
        "me@example.com",
        "wrong",
    );
    assert!(matches!(bad.verify(), Err(CloudError::Auth(_))));
}

#[test]
fn webdav_uploads_are_conditional() {
    let etag = Arc::new(Mutex::new("v1".to_string()));
    let e2 = etag.clone();
    let srv = Server::start(move |r: &Seen| match (r.method.as_str(), r.path.as_str()) {
        ("MKCOL", _) => (405, vec![], vec![]),
        ("PUT", "/dav/NoteTypeSys/A.notes") => {
            let cur = e2.lock().unwrap().clone();
            match (r.header("if-match"), r.header("if-none-match")) {
                (Some(m), _) if m != format!("\"{cur}\"") => (412, vec![], vec![]),
                (None, Some("*")) if cur != "none" => (412, vec![], vec![]),
                _ => {
                    *e2.lock().unwrap() = "v2".into();
                    (204, vec![], vec![])
                }
            }
        }
        ("PROPFIND", "/dav/NoteTypeSys/A.notes") => (
            207,
            vec![],
            dav_multistatus(&[("/dav/NoteTypeSys/A.notes", false, 3, &e2.lock().unwrap())])
                .into_bytes(),
        ),
        ("DELETE", _) => (204, vec![], vec![]),
        _ => (404, vec![], vec![]),
    });
    let d = WebDav::new(
        Arc::new(PlainClient),
        &format!("{}/dav", srv.base),
        "a",
        "b",
    );
    let existing = RemoteFile {
        id: "A.notes".into(),
        name: "A.notes".into(),
        size: 1,
        modified: Utc::now(),
        rev: "v1".into(),
    };
    let up = d.upload("A.notes", b"new", Some(&existing)).unwrap();
    assert_eq!(up.rev, "v2");
    assert_eq!(
        d.upload("A.notes", b"again", Some(&existing)).unwrap_err(),
        CloudError::Conflict,
        "the stale etag must be refused"
    );
    assert_eq!(
        d.upload("A.notes", b"fresh", None).unwrap_err(),
        CloudError::Conflict,
        "a new upload must not overwrite a file that exists"
    );
    d.trash(&up).unwrap();
}

#[test]
fn webdav_share_links_use_the_nextcloud_api_only_when_available() {
    let srv = Server::start(|r: &Seen| {
        if r.path
            .starts_with("/ocs/v2.php/apps/files_sharing/api/v1/shares")
            && r.header("ocs-apirequest") == Some("true")
            && String::from_utf8_lossy(&r.body).contains("shareType=3")
        {
            json_resp(json!({"ocs": {"data": {"url": "https://cloud.example/s/AbC123"}}}))
        } else {
            (404, vec![], vec![])
        }
    });
    let f = RemoteFile {
        id: "A".into(),
        name: "A.notes".into(),
        size: 1,
        modified: Utc::now(),
        rev: "e".into(),
    };
    let nc = WebDav::new(
        Arc::new(PlainClient),
        &format!("{}/remote.php/dav/files/me", srv.base),
        "a",
        "b",
    );
    assert_eq!(nc.share_link(&f).unwrap(), "https://cloud.example/s/AbC123");
    let other = WebDav::new(Arc::new(PlainClient), "http://dms.example/webdav", "a", "b");
    assert!(matches!(
        other.share_link(&f),
        Err(CloudError::Unsupported(_))
    ));
}

// ---- plain folder

#[test]
fn a_plain_folder_provider_detects_conflicts_and_keeps_a_trash() {
    let dir = tempfile::tempdir().unwrap();
    let p = LocalFolder::new(dir.path(), "iCloud Drive");
    assert!(p.list().unwrap().is_empty());
    let a = p.upload("A.notes", b"one", None).unwrap();
    assert_eq!(p.list().unwrap().len(), 1);
    assert_eq!(p.download(&a).unwrap(), b"one");
    assert_eq!(
        p.upload("A.notes", b"clash", None).unwrap_err(),
        CloudError::Conflict
    );
    std::thread::sleep(std::time::Duration::from_millis(15));
    let b = p.upload("A.notes", b"two!", Some(&a)).unwrap();
    assert_ne!(a.rev, b.rev);
    assert_eq!(
        p.upload("A.notes", b"three", Some(&a)).unwrap_err(),
        CloudError::Conflict,
        "the first version is stale now"
    );
    assert!(p.upload("../evil.notes", b"x", None).is_err());
    p.trash(&b).unwrap();
    assert!(p.list().unwrap().is_empty());
    assert!(
        dir.path()
            .join("NoteTypeSys/.trash")
            .read_dir()
            .unwrap()
            .count()
            == 1
    );
    assert!(matches!(p.share_link(&b), Err(CloudError::Unsupported(_))));
}

#[test]
fn the_config_round_trips_without_secrets() {
    let dir = tempfile::tempdir().unwrap();
    let c = CloudConfig {
        google: OAuthApp {
            client_id: "g".into(),
            client_secret: None,
        },
        webdav_url: "https://x/dav".into(),
        webdav_email: "me@x".into(),
        ..Default::default()
    };
    c.save(dir.path()).unwrap();
    assert_eq!(CloudConfig::load(dir.path()), c);
    assert!(
        !fs::read_to_string(dir.path().join("config.json"))
            .unwrap()
            .contains("password")
    );
}
