# Windows 0.10.0 installer and signed updater qualification

Date: 2026-12-14. Desktop source: 972011ec45be7e4d22c271e900f1fca044dc22b6; engine 0.18.0.

## Disposable Windows lifecycle

[Run 49371079242](https://github.com/LevapVeeskela/lv24-seo-optimizer-desktop/actions/runs/49371079242), job 151943756212, completed successfully. Downloaded artifact windows-installer-lifecycle, installer-lifecycle.json reports:

- baseline_install (0.9.9 / engine 0.15.3)
- upgrade (0.10.0 / engine 0.18.0)
- manual_rollback
- signed_check_download_install (ephemeral test key, loopback)
- uninstall_preserves_data

Candidate installer SHA-256: 93f9e56b19a3d79d36df13de2f4ba28a7f015eefc89a3188f7d7453e41f9bdf1. The script checks engine inventory and synthetic marker preservation. No production signing key is used in this lifecycle.

## Independent verification of release-workflow Windows artifact

[Run 49360529526](https://github.com/LevapVeeskela/lv24-seo-optimizer-desktop/actions/runs/49360529526), source SHA above, artifact desktop-windows-x64 (ID 16794444026). This is the publish-enabled workflow's staged artifact, not the build-only artifact or a published release.

- NSIS SHA-256: 24d5f85c8e50cf0ace11a52e41f7d7fbefb4e8624cf371066bfd9dd9b2847643.
- Portable ZIP SHA-256: 8e24f2bba34e81630ca21a1f1cfe64a0e56f3bd5de63b168db7d991a8951c57f; matches adjacent checksum file.
- Independent Python cryptography 51.0.1 Ed25519 verification: PASS for BLAKE2b-512 prehash of NSIS bytes and global signature over raw signature concatenated with trusted comment. Public key from exact source tauri.conf.json; key ID and signed version 0.10.0 checked.
- Appending one byte to payload and replacing signed comment version with 0.10.1: both rejected by Ed25519 verification.
- Signature matches staged updater-windows-x86_64.json.
- Exit 0. No installer executed on Home; no private key accessed.

To reproduce, download the named artifact with gh run download, then run the adjacent verifier with Python and the existing cryptography package. No provider credentials, network inference or GPU needed for verification. This does not prove OS code signing, lifecycle of the public release artifact, or publication. At observation, ARM64 was queued and GitHub release v0.10.0 was absent.
