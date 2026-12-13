use crate::tests::Fixture;
use serde_json::json;

#[test]
fn a_certification_needs_this_revision_and_a_client_version() {
    let fixture = Fixture::new();
    let certify = |values| fixture.call("certifyProvider", values);

    let accepted = certify(json!({"provider": "codex", "adapterRevision": 1, "clientVersion": "1.0"}));
    let refused = [
        certify(json!({"provider": "codex", "adapterRevision": 2, "clientVersion": "1.0"})),
        certify(json!({"provider": "codex", "adapterRevision": 1, "clientVersion": " "})),
        certify(json!({"provider": "codex", "adapterRevision": 1})),
        certify(json!({"provider": "codex", "adapterRevision": 1, "clientVersion": "1".repeat(257)})),
        certify(json!({"provider": "unknown", "adapterRevision": 1, "clientVersion": "1.0"})),
    ];

    assert_eq!(accepted.unwrap(), json!({"certified": true, "adapterRevision": 1}));
    assert!(refused.iter().all(Result::is_err));
    assert_eq!(fixture.database().query_row("SELECT count(*) FROM provider_verifications", [], |row| row.get::<_, i64>(0)).unwrap(), 1);
}

#[test]
fn a_blob_whose_bytes_changed_is_not_restored() {
    let fixture = Fixture::new();
    let main = fixture.conversation("claude");
    fixture.archive(json!({})).unwrap();
    let other = crate::files::compress(b"other").unwrap();
    fixture.database().execute("UPDATE blobs SET bytes=? WHERE hash=(SELECT hash FROM artifacts WHERE root='claude' LIMIT 1)", [other]).unwrap();

    let restored = fixture.restore();

    assert_eq!(restored.unwrap_err().to_string(), "Archive verification failed; source files kept");
    assert!(!main.exists());
}
