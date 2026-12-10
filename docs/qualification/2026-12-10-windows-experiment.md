# Windows native experiment lifecycle qualification — 2026-12-10

Actual Windows Tauri/WebView2, isolated debug build, synthetic 20-pair workspace.
Desktop source 4a7475f41e1ad2a6f2720a8fc490f4cc5fd67874 (#56 head, merged as 43ec2de).
Backend 91a95955b7772bdb169e0cf54e7466c8e14c0212, development CLI 0.18.0.
Offline Cargo, frontend typecheck/build passed (existing chunk/import warnings).

Build: npm run tauri -- build --debug --no-bundle --config <override.json>.
Override identifier by.lv24.seo.desktop.qualification.w8, distinct productName,
loopback-only HTTPS updater endpoint https://127.0.0.1:18131/latest.json (no server).
Copy binary outside checkout. Launch with LV24_SEO_BIN pointing to source CLI,
WEBVIEW2_USER_DATA_FOLDER pointing at fresh test directory; remove cloud review
keys from child environment. Seed isolated settings with synthetic seo.toml.
Use Backend tests/unit/test_experiments.py fixture and Desktop experimentDraft.ts
serializer. Actual app displayed synthetic workspace and engine 0.18.0.

| Actual native gate | Outcome |
|---|---|
| Launch, Diagnostics > Experiments, OS archive folder picker | PASS |
| Preview registration | PASS, no write |
| Native Cancel | PASS, no write |
| Repeat preview and native OK | PASS, exact protocol bytes |
| Inspect registered experiment | PASS |
| Calculate power (effect 10, SD 0.1, target 0.8, design 1) | PASS shown |
| Enter three stored collection IDs, default unknown attestations, preview | PASS, inconclusive; exact expected digest, no write |
| Native archive confirmation | PASS, result file digest matches |
| Preview terminal decision | PASS, expected digest, no write |
| Native decision confirmation | PASS, completed / review_finished and digest displayed |
| Independent canonical decision verification and Backend status | PASS, one inconclusive result, strict-incomplete |
| Source SQLite | Byte-identical |
| Native app close | Exit 0 |

UI Automation targeted the exact owned PID/window and matched native dialog title,
archive and expected digest before clicking actual controls. No injected Tauri
invocations. Date input automation (ValuePattern, spinner, guarded keyboard)
did not populate a date, so exact prepared draft was generated externally with
the real Desktop serializer. Native date entry and draft-save dialog remain
unqualified; this does not demonstrate a user-facing date bug. A test script
initially waited for the disabled evaluation button before entering IDs; corrected
sequence passed. Initial decision verification incorrectly compared whole-file
SHA against body digest; independently recomputed canonical body and exact full
record passed, without repeating the write.

Hashes and sizes in windows-experiment.json. Four archive files, 20 observed
pairs, unknown confounders, no automatic action. Backend preview/status request
count 0; no cloud calls or deployment. No system-wide traffic capture. This
does not qualify packaged release, signed updater/restart, real-site data,
cloud consent, ANN GUI or native macOS. One-session diagnostic, not E2E CI.
