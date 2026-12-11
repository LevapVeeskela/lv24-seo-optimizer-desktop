# Windows native cloud consent and failure-accounting qualification — 2026-12-11

Desktop source 65d2c8340134cf69765517b9a70bdfad552fbf63 (#61);
Backend source a2855940664b859593cd7f8dc500022c51e035e8. Offline debug
Tauri/WebView2 build with isolated application identifier and loopback-only
updater override, fresh WebView directory, synthetic evidence graph fixture
from Backend tests/unit/test_evidence_graph.py. All three provider API-key
environment variables removed before launch and checked absent. No paid call,
production workspace, real key or release used.

| Gate | Observation |
|---|---|
| Inspect two synthetic crawl runs, build review catalogue | PASS |
| Choose OpenAI / synthetic-planner and Groq / synthetic-reviewer | PASS |
| Actual native confirmation | Correct provider/model identities, both exact digests, cost warning, no tools/writes |
| Native Cancel | CANCELLED / Cloud review cancelled |
| Repeat confirmation | AUTH_REQUIRED / configure LV24_SEO_OPENAI_API_KEY for cloud review |
| New failure accounting in GUI | All four counts/tokens zero; no misleading possible-billing or incomplete-accounting notice |
| Synthetic SQLite | Byte-identical |
| App close and isolated settings restoration | Exit 0, restored |

Automation matched the owned PID, unique native dialog class, title prefix,
and expected text/digests before interacting with native buttons. An earlier
attempt used an exact title comparison and timed out; the actual dialog
remained open. Corrected scoped title matching and main-window selection passed.
No direct IPC injection or real provider traffic. Backend preflight prevents
requests with absent credentials; no system-wide network capture was made.
This qualifies consent and missing-credential refusal, not provider availability,
billing, actual cloud inference, macOS, signed installer or updater.

Graph SHA-256: 5904f563cc1ca4af8c281b26d680e6c0ff044ed3104ce3caf3a733db8e371b4a.
Catalogue SHA-256: 5ac7f91218e5bf725004b7ca76c4cc127b566bfba4c574968e85b9b0415c804a.
SQLite SHA-256: 6d25560fd8e25f5daac1e3d22396affca702e3815d655521dcaf34f144fdd306.
Binary SHA-256: f266e97f2114365add32fada14a1b1f396f2912840f94f234de39a34c5b621ae.
