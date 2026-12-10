# Windows native draft authoring qualification — 2026-12-10/11

Desktop source 1566a5ebfe5263c737e58a6d376afa27eacdea53 (#59), Backend
91a95955b7772bdb169e0cf54e7466c8e14c0212, source CLI 0.18.0.
Offline debug build using the isolated application identity and loopback-only
updater override documented in the prior experiment qualification. New private
WebView data folder and fresh empty archive. Existing synthetic 20-pair fixture,
no real-site data, no provider writes or cloud calls.

| Gate in actual Windows Tauri/WebView2 | Outcome |
|---|---|
| Navigate Diagnostics > Experiments and select fresh archive in native picker | PASS |
| Input all fields with UI Automation, including direct ISO date | PASS |
| 2026-02-30 | Rejected; localized error shown, Preview disabled |
| Replace invalid date with 2026-10-01 | PASS |
| Preview exact serialized draft | PASS; expected filename visible, archive empty |
| Native Cancel | PASS; archive empty |
| Native OK | PASS; exact 2429-byte draft, SHA-256 matches independent serializer |
| Registration inputs automatically populated | PASS; exact filename and digest |
| Edit then restore hypothesis, preview and confirm duplicate | Refused; error shown, SHA/mtime/file count unchanged |
| SQLite | Exact original digest |
| Close app | Exit 0 |

UI Automation targeted the isolated owned PID. Native picker and confirmation
dialogs were genuine OS dialogs; the action matched the exact archive, filename,
digest and byte count before confirmation. No direct invocation injection.
The preceding native lifecycle test used an externally prepared draft because
the segmented date control could not be automated; this follow-up directly
exercised the revised date field and the save path, without precreating a draft.

The test does not establish trusted preregistration time, live SEO effect,
packaged installer/updater or macOS behavior. The UI supports direct ISO dates
instead of the segmented native calendar. Strict backend validation remains
authoritative. This is one native integration session, not cross-platform CI.

Binary SHA-256: 6f918947b75fb4bfdf6adcfe4428ecfa92ec6f05b0151c659ce99320bafe82b5.
Draft SHA-256: 2c7432a3e2d8cb1637eef5b73167efd663af075491d3256d6719412dbe27889b.
Original DB SHA-256: 563fd65ec522deb7af97880378e1aa0b183e225edd51bbd33138dea56dcd5056.
