# LV24 SEO Optimizer Desktop 0.10.0 — release candidate

Status: source candidate only; Desktop 0.9.9 remains the published version.
Engine target: 0.18.0 / schema 17 (candidate). The previous 0.16.0 engine at tag 998ed40 was qualified for recovery, but lacks the new evidence features. The 0.18.0 sidecar checksums have been reset; regenerate from actual released builds, and check contracts against the published engine before shipping.

- Offline Regression compares two user-selected HTML snapshots (up to 500 KB each) using the fixed markup or literal JSON-LD profile. The gate distinguishes passed (0), unknown (5) and failed (6); it never renders or fetches snapshots.
- Crawl can explicitly request native bounded heading/link observations; the existing JSON export preserves the raw observation envelope, coverage and fingerprint. CSV remains an issue-only export. Review URL query parameters before sharing.
- Topic Analysis accepts a native-dialog-approved JSON manifest (v1 lexical or v2 supplied embeddings, up to 2 MB). It shows bounded clusters and lexical competitor heading-gap candidates, preserving unassigned and unknown evidence. No model inference, remote fetching or provider writes are exposed.
- Diagnostics includes Content Decay for two explicit stored final page-only GSC collection SHA-256 IDs in the active workspace. It compares exact matched pages with the engine default thresholds, preserves unmatched counts and provider-limited coverage, and never fetches provider data.
- Diagnostics includes a GEO policy tab with observed robots and llms.txt status, a fixed AI crawler/path matrix, unknown evidence and explicit limitations. Only a public HTTP(S) origin is accepted. Offline fixtures use a deterministic mock transport through the installed CLI.
- Diagnostics includes an AEO tab for a user-selected public page URL; Rust allows only the read-only geo content command, fixed strict JSON flags, and no config, file or write arguments. Observed counts and unknown evidence are distinct; no citation or ranking score is computed.

- Integrations now has a local read-only recovery evidence card with bounded pages of
  indexing attempts, per-URL dispatch/receipt evidence, operator attestation, settlement
  and handoff details, and report delivery history.
- Rust only allows the two local listing commands with bounded limit/offset and a positive
  attempt ID for indexing detail. No reconcile, settle, resume, provider write or token
  is exposed by this card. Operators use the engine CLI for those operations.
- Dispatch intent does not establish provider acceptance or indexing. A missing journal
  is unavailable, not an empty history. A recovery candidate is not dispatch permission.
- Source fixtures are generated from the exact tagged engine on synthetic local SQLite
  records; the published-package contract check returned identical bytes.
- The published Desktop 0.9.9 installer and updater are unchanged until qualification.

## Upgrade safety

Back up the workspace before starting the new engine. Stop older scheduled writers and Desktop instances before migrating SQLite to schema 17. Never point an older engine at a migrated database; restore a verified pre-upgrade backup for rollback. The recovery view is read-only with respect to provider actions and settlement; opening an older workspace may run additive engine schema migrations.

## Release qualification

Run exact-head CI, build-only four-platform workflow, inspect each target checksum report and test installation/offline launch and updater behavior on clean OS environments. OS packages remain unsigned (Windows/Linux) or ad-hoc signed (macOS); updater signatures are required for publication. The owner-gated publish job needs repository-owner approval. Do not advertise an installer or updater path as verified before testing it.
