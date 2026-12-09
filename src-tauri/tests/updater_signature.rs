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
    updater_at(key, std::path::Path::new("runtime-path/app"))
}

fn updater_at(key: &str, path: &std::path::Path) -> Updater {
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
        .executable_path(path)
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

// Generated with Tauri CLI 2.13.0 and an ephemeral test-only signing key.
// Only public key and signatures are retained; payloads are synthetic bytes,
// never executed. This exercises the real AppImage replacement branch.
#[cfg(target_os = "linux")]
#[test]
fn signed_appimage_replacement_preserves_mode_and_rejects_bad_updates() {
    use std::{fs, os::unix::fs::PermissionsExt};
    const KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDc4NTU0RUE1MTIwRTRDM0YKUldRL1RBNFNwVTVWZUVjQ1ZJajF4VDYwaGVEMnp0eE5Xdm1XSE1VSlg3UXRrWVA3MmxEQ0ZHN0wK";
    const ELF_SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVRL1RBNFNwVTVWZURqTHdzOXJOckFyZ3pRbjhXOGo5UjdFR0t1akwvMHJyWWg1MWxrcGFWZ0lKQ0Y2ZHJLc25YYUhjYkx6aUZjUWJLOVRPd1FKMm9ldFIzUUVFRUpCaHdNPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk2ODUzNTQ5CWZpbGU6RUxGX1NJR05BVFVSRQl2ZXJzaW9uOjIuMC4wCm5mUG1GTzVQR0FoNldHMGFFMElyQjNhWkdza2VXSjMxcVBhS1dlWVBTNTJsa3ZFYjgwTTc0MnhVOThlOFNLY204ZkllUWp1QUhqVXhmR0RPTVg0aENnPT0K";
    const INVALID_SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVRL1RBNFNwVTVWZUl1V1dyemQ1WVBsbTI3VGF0MHI3T2VtOGFoTnRjeDAwQzNwalkvaTFtWHk4ckZZaFNRY0wxSk05MXN3d2NpUms3WjZvVnRoMjJCeElGZ3dGK3AzYWdJPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk2ODUzNTQ5CWZpbGU6SU5WQUxJRF9TSUdOQVRVUkUJdmVyc2lvbjoyLjAuMQpGUUZ6MG04Y3RPZFJQVnIrQ1JNOWRHKzIvanVyZW1nbE5WdVNwVitpWVhRQ0tEZE0zRVFhTW1FVFIrZnBMYUdFeWRvUVk2Ni9YdXRrT1RxMy9FVXRCUT09Cg==";
    const NEW: &[u8] = b"\x7fELFsynthetic updater test only; never execute this deliberately non-runnable fixture\n";
    const INVALID: &[u8] = b"not an executable payload\n";
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.AppImage");
    let old = b"\x7fELFold synthetic payload\n";
    fs::write(&path, old).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o750)).unwrap();
    let updater = updater_at(KEY, &path);
    let valid = updater
        .restore_update(manifest("2.0.0", ELF_SIGNATURE))
        .unwrap()
        .unwrap();
    let invalid = updater
        .restore_update(manifest("2.0.1", INVALID_SIGNATURE))
        .unwrap()
        .unwrap();
    // Even correctly signed bytes in a wrong format must leave the old file alone.
    invalid.verify(INVALID).unwrap();
    assert!(matches!(
        invalid.install(INVALID),
        Err(Error::InvalidUpdaterFormat)
    ));
    assert_eq!(fs::read(&path).unwrap(), old);
    assert!(valid.install(b"tampered").is_err());
    assert_eq!(fs::read(&path).unwrap(), old);
    valid.install(NEW).unwrap();
    assert_eq!(fs::read(&path).unwrap(), NEW);
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o750
    );
    assert!(invalid.install(INVALID).is_err());
    assert_eq!(fs::read(&path).unwrap(), NEW);
}
