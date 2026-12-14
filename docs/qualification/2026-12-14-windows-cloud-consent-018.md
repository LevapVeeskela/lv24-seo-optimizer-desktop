# Windows native cloud consent - engine 0.18.0 / Desktop 0.10.0 candidate

Qualified 2026-12-14 in a synthetic local QA workspace. Desktop PR #67
source ece8778f0872b9cc83f5ba7e6744d090af1548be and merged main
972011ec45be7e4d22c271e900f1fca044dc22b6 have identical Git tree
96aed9225cc96e5fc0c840de8e6904733dbf702b. Engine CLI reported 0.18.0;
immutable engine tag 3d5483693795236ab5493a56d468c222fea719b4.

Isolated debug Tauri QA binary, separate application identifier,
loopback-only updater endpoint, synthetic SQLite workspace and isolated
WebView data. Cloud credential environment variables cleared. Final
WebView2 launch disabled GPU/compositing and enabled accessibility.

| Native gate | Observation |
|---|---|
| Evidence graph and action catalogue | PASS |
| Selected models | OpenAI / synthetic-planner; Groq / synthetic-reviewer |
| Native confirmation | Exact digests, identities, cost warning, no tools/writes/retries/execution |
| Cancel | CANCELLED |
| Repeat confirmation, OK | AUTH_REQUIRED |
| Started model HTTP attempts | 0/2 |
| Started cloud HTTP attempts | 0 |
| Validated responses | 0/0 |
| Validated reported tokens | 0 |
| Synthetic SQLite before/after | Byte-identical |
| Final script exit | 0 (13.684 s remote duration) |
| Cleanup | QA PID absent; isolated settings removed |

Graph SHA-256: 5904f563cc1ca4af8c281b26d680e6c0ff044ed3104ce3caf3a733db8e371b4a.
Catalogue SHA-256: 5ac7f91218e5bf725004b7ca76c4cc127b566bfba4c574968e85b9b0415c804a.
SQLite SHA-256: 6d25560fd8e25f5daac1e3d22396affca702e3815d655521dcaf34f144fdd306.
QA binary SHA-256: f122a9c8574270bbdeb9ff976d289621d47979f2ee71aa2ac3ea384ac1beb561.
Retained local QA script SHA-256: 4d8b4a0c5fe52d924ddb523875d070058f08981e47477eba167117a4103356c7
(native-w8-018-textpattern-aea2920e-ed82-40ad-8ef0-254b625d0633.ps1).

Earlier attempts were not passes: accessibility was incomplete,
locale followed WebView storage/system rather than settings.json, EN
used UIA TogglePattern, text counters were split, and native controls
appeared as Pane/CommandButton_1 and _2, not conventional buttons.
Final automation matches owned PID, dialog class/title and exact
content/digests before actual native button clicks, then verifies
CANCELLED, AUTH_REQUIRED and all four counters. No direct IPC injection.

Supplementary offline regression: Desktop consilium model/panel 12 passed;
Backend failure receipts/secret storage 24 passed, one platform skip.
HTTP transport mocked; secret tests disable real keyring.
No actual cloud model call or production workspace used. This qualifies
debug QA consent, not installed release binary, signed updater lifecycle,
provider availability, billing or a system-wide network capture.
