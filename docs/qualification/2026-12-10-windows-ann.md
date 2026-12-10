# Windows native persistent ANN qualification — 2026-12-10

Actual isolated Tauri/WebView2 debug binary from Desktop #56 head
4a7475f41e1ad2a6f2720a8fc490f4cc5fd67874 (merged as 43ec2de).
Backend source 91a95955b7772bdb169e0cf54e7466c8e14c0212, CLI 0.18.0.
Same binary and isolated application identity as the experiment qualification.
No real project, installer, signing key, cloud call or GPU.

Two synthetic graph snapshots prepared using Backend tests/unit/test_evidence_graph.py.
Verified vector sidecars generated with actual Qwen3-Embedding-0.6B Q8_0,
llama.cpp 9294, CPU, 1024 dimensions, four threads, loopback port 18132.
Reproduce preparation with windows-ann-prepare.py.txt, Backend src and
tests/unit on PYTHONPATH, and fresh output directory, verified llama-server
executable and GGUF paths. The script bounds the owned server lease.

| Gate | Outcome |
|---|---|
| Diagnostics > Knowledge and actual OS folder picker | PASS |
| ANN (64), exact manifest digest, local model | PASS |
| Preview index | PASS; no new artifact |
| Native confirmation includes directory, model and digests | PASS |
| Confirm creation | PASS; 10172 bytes, exact expected SHA-256 |
| GUI uses returned index digest | PASS |
| GUI search after restarting verified model | PASS; 10 ranked labels match reference |
| Independent persistent CLI against transient reference | PASS; all 10 graph-scoped node identities match |
| Original files, including DB and sidecars | All 8 SHA-256 unchanged |
| Native app and owned model servers | Exit 0 |

The first UI attempt used English button names while the app restored Russian;
switching locale allowed navigation. The first model lease expired before GUI
search, correctly displaying UPSTREAM_UNAVAILABLE; restarting the verified model
resolved it. Independent strict CLI exit 5 with ok=true/truncated=true reflects
a 10-result limit over 25 candidates. Each successful query made one local
embedding request including compatibility probes. All 25 nodes fit the 64
candidate budget: this qualifies integration, not approximation or scaling.

Only ranked labels were compared directly in the GUI; independent CLI compared
graph-scoped node IDs. No system-wide traffic capture. No signed updater,
macOS, live cloud or release qualification. Native date entry/draft save
remain open.
