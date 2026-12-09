//! Offline cryptographic integration against the actual pinned updater.
//! Public test vectors from tauri-plugin-updater 2.14.1 offline_tests
//! (Apache-2.0 OR MIT); no production keys or valid installer execution.

use serde_json::{json, Value};
use tauri::test::{mock_builder, mock_context, noop_assets};
use tauri_plugin_updater::{Error, Updater, UpdaterExt};

const PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEE0OUVGNDc0NkZBNkU2RDcKUldUWDVxWnZkUFNlcERHV2cyYno4bjZBclFuQk13Z1FLMWdlVm9zb3JjYkx6Y3VuRCtLSitjWWU=";
const SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUWDVxWnZkUFNlcFBGMnpzanZQL0wvVFF0QkxSbldSdmFxKzRvbUsxVUV1Z3RRcC9VU3JHaUkxdjc2MnNEeTNpZDNhb3I3YlJDOUVUeWVvdDZsTUhIcldvWjVoalVNMVFjPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzkxNjQ5MDUxCWZpbGU6cGF5bG9hZAl2ZXJzaW9uOjIuMC4wCkREcTJDTE9FbDVjUW1DMmVKUkhsblpQVlZpT1pzdTFDanBQS1FvZWk0QS9YQmZrRHFHTzBCK1FNcmNySGdFUTVxVjNtbmU3NXRkRldoSnBxVVhoOUFBPT0=";
const UNVERSIONED_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXkgRTc2MjBGMTg0MkI0RTgxRgpSV1FmNkxSQ0dBOWk1M21sWWVjTzRJelQ1MVRHUHB2V3VjTlNDaDFDQk0wUVRhTG43M1k3R0ZPMw==";
const UNVERSIONED_SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIG1pbmlzaWduIHNlY3JldCBrZXkKUlVRZjZMUkNHQTlpNTU5cjNnN1YxcU55SkRBcEdpcDhNZnFjYWRJZ1Q5Q3VoVjNFTWhIb04xbUdUa1VpZEYvejdTcmxRZ1hkeThvZmpiN2JOSkp5bERPb2NyQ284S0x6WndvPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNjMzNzAwODM1CWZpbGU6dGVzdAlwcmVoYXNoZWQKd0xNRGp5OUZMQXV4WjNxNE5sRXZrZ3R5aHJyMGd0VHU2S0M0S0JKZElUYmJPZUFpMXpCSVlvMHY0aVRndDhqSnBJaWRSSm5wOTRBQlFrSkFnQW9vQlE9PQ==";

fn updater(key: &str) -> Updater {
    let source: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    let mut config = source["plugins"]["updater"].clone();
    assert_eq!(config["requireSignedVersion"], true);
    config["pubkey"] = json!(key);
    config["endpoints"] = json!(["https://example.invalid/update"]);
    let mut context = mock_context(noop_assets());
    context
        .config_mut()
        .plugins
        .0
        .insert("updater".into(), config);
    let app = mock_builder()
        .plugin(
            tauri_plugin_updater::Builder::new()
                .target("test-target")
                .build(),
        )
        .build(context)
        .unwrap();
    app.updater_builder()
        .executable_path("runtime-path/app")
        .no_proxy()
        .configure_client(|_| panic!("offline signature test must not make network requests"))
        .build()
        .unwrap()
}

fn manifest(version: &str, signature: &str) -> Value {
    json!({
        "version": version,
        "platforms": {
            "test-target": {
                "url": "https://example.invalid/payload",
                "signature": signature
            }
        }
    })
}

#[test]
fn signed_payload_verifies_and_modified_bytes_fail_before_install() {
    let updater = updater(PUBLIC_KEY);
    let update = updater
        .restore_update(manifest("2.0.0", SIGNATURE))
        .unwrap()
        .unwrap();
    update.verify(b"test").unwrap();
    assert!(update.verify(b"tampered").is_err());
    // The real install method must reject invalid bytes before touching the OS.
    assert!(update.install(b"tampered").is_err());
}

#[test]
fn signed_version_is_required_and_cannot_be_substituted() {
    let updater = updater(PUBLIC_KEY);
    let swapped = updater
        .restore_update(manifest("2.0.1", SIGNATURE))
        .unwrap()
        .unwrap();
    assert!(matches!(
        swapped.verify(b"test"),
        Err(Error::SignedVersionMismatch { .. })
    ));
    assert!(swapped.install(b"test").is_err());
    let unsigned_version = super_updater_unversioned();
    let update = unsigned_version
        .restore_update(manifest("2.0.0", UNVERSIONED_SIGNATURE))
        .unwrap()
        .unwrap();
    assert!(matches!(
        update.verify(b"test"),
        Err(Error::MissingSignedVersion)
    ));
    assert!(update.install(b"test").is_err());
}

fn super_updater_unversioned() -> Updater {
    updater(UNVERSIONED_KEY)
}
