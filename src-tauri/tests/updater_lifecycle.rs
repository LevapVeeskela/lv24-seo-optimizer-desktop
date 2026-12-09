//! Real signed NSIS download/install. Intentionally ignored outside dedicated CI.
#![cfg(windows)]

use serde_json::{json, Value};
use std::{env, fs, path::Path, time::Duration};
use tauri::test::{mock_builder, mock_context, noop_assets};
use tauri_plugin_updater::UpdaterExt;

#[test]
#[ignore = "executes an installer only on a disposable hosted runner"]
fn disposable_signed_nsis_update() {
    assert_eq!(env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    assert_eq!(
        env::var("RUNNER_ENVIRONMENT").as_deref(),
        Ok("github-hosted")
    );
    assert_eq!(env::var("RUNNER_OS").as_deref(), Ok("Windows"));
    let root = fs::canonicalize(env::var("RUNNER_TEMP").unwrap()).unwrap();
    let exe = fs::canonicalize(env::var("LV24_QA_INSTALLED_EXE").unwrap()).unwrap();
    assert!(exe.starts_with(&root));
    assert_eq!(exe.file_name().unwrap(), "lv24-seo-desktop.exe");
    let endpoint = env::var("LV24_QA_MANIFEST").unwrap();
    let port = endpoint
        .strip_prefix("http://127.0.0.1:")
        .and_then(|v| v.strip_suffix("/manifest.json"))
        .unwrap()
        .parse::<u16>()
        .unwrap();
    assert!(port > 0);
    let public = fs::canonicalize(env::var("LV24_QA_PUBLIC_KEY").unwrap()).unwrap();
    assert!(public.starts_with(&root));
    let source: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    let mut config = source["plugins"]["updater"].clone();
    assert_eq!(config["requireSignedVersion"], true);
    let public_key = fs::read_to_string(public).unwrap();
    assert_ne!(config["pubkey"], public_key.trim());
    config["pubkey"] = json!(public_key.trim());
    config["endpoints"] = json!([endpoint]);
    // Loopback only; never modify the production configuration.
    config["dangerousInsecureTransportProtocol"] = json!(true);
    let mut context = mock_context(noop_assets());
    context.package_info_mut().version = "0.9.9".parse().unwrap();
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
    let updater = app
        .updater_builder()
        .executable_path(Path::new(&exe))
        .no_proxy()
        .timeout(Duration::from_secs(60))
        .restart_after_install(false)
        .installer_args(["/S", "/NS"])
        .build()
        .unwrap();
    tauri::async_runtime::block_on(async {
        let update = updater
            .check()
            .await
            .unwrap()
            .expect("expected newer candidate");
        let bytes = update.download(|_, _| {}, || {}).await.unwrap();
        assert!(!bytes.is_empty());
        // Real plugin verifies signature and launches NSIS, then exits this process.
        update.install(&bytes).unwrap();
        panic!("Windows updater unexpectedly returned after launching installer");
    });
}
