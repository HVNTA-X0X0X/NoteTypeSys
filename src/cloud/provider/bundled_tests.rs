use super::*;

#[test]
fn the_shipped_registrations_parse_and_the_users_own_keys_win() {
    let b = bundled();
    assert_eq!(b.cloudkit.environment, "production");
    // simulate a publisher's build
    let mut shipped = b.clone();
    shipped.google.client_id = "shipped-google".into();
    shipped.microsoft.client_id = "shipped-ms".into();
    shipped.cloudkit.container = "iCloud.shipped".into();
    shipped.cloudkit.api_token = "tok".into();
    let empty = CloudConfig::default();
    let e = empty.with_defaults(&shipped);
    assert_eq!(
        (
            e.google.client_id.as_str(),
            e.microsoft.client_id.as_str(),
            e.cloudkit.container.as_str()
        ),
        ("shipped-google", "shipped-ms", "iCloud.shipped")
    );
    let mut mine = CloudConfig::default();
    mine.google.client_id = "mine".into();
    assert_eq!(mine.with_defaults(&shipped).google.client_id, "mine");
    assert_eq!(
        mine.with_defaults(&shipped).microsoft.client_id,
        "shipped-ms"
    );
}

#[test]
fn registrations_come_from_clients_json_and_build_time_values_win() {
    let json = r#"{"google":{"client_id":" a.apps.googleusercontent.com ","client_secret":""},"microsoft":{"client_id":"11111111-2222-3333-4444-555555555555"},"cloudkit":{"container":"","api_token":"","environment":""}}"#;
    let c = bundled_from(json, &[]);
    assert_eq!(c.google.client_id, "a.apps.googleusercontent.com");
    assert_eq!(c.google.client_secret, None, "an empty secret is no secret");
    assert_eq!(c.cloudkit.environment, "production");
    let c = bundled_from(
        json,
        &[
            (
                "/microsoft/client_id",
                Some("99999999-2222-3333-4444-555555555555"),
            ),
            ("/google/client_secret", Some("  ")),
            ("/cloudkit/container", None),
        ],
    );
    assert_eq!(
        c.microsoft.client_id,
        "99999999-2222-3333-4444-555555555555"
    );
    assert_eq!(
        c.google.client_secret, None,
        "a blank override changes nothing"
    );
    assert!(bundled_from("not json", &[]).google.client_id.is_empty());
}

#[test]
fn typos_in_registrations_are_named_and_empty_ones_are_fine() {
    assert!(registration_problems(&CloudConfig::default()).is_empty());
    let mut c = CloudConfig::default();
    c.google.client_id =
        "1234567890-abcdefghijklmnopqrstuvwxyz012345.apps.googleusercontent.com".into();
    c.google.client_secret = Some("GOCSPX-abcdefghijklmnop".into());
    c.microsoft.client_id = "11111111-2222-3333-4444-555555555555".into();
    c.cloudkit.container = "iCloud.com.example.notesys".into();
    c.cloudkit.api_token = "a".repeat(64);
    c.cloudkit.environment = "production".into();
    assert_eq!(registration_problems(&c), Vec::<String>::new());
    c.google.client_id = "my-client".into();
    c.microsoft.client_id = "not-a-guid".into();
    c.cloudkit.container = "com.example".into();
    c.cloudkit.api_token = "short".into();
    c.cloudkit.environment = "prod".into();
    assert_eq!(registration_problems(&c).len(), 5);
}

#[test]
fn the_registrations_shipped_in_this_build_are_well_formed() {
    let problems = registration_problems(&bundled());
    assert!(
        problems.is_empty(),
        "fix assets/cloud/clients.json: {problems:?}"
    );
}
