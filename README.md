# Centerstage Mk4

Live performance management and teleprompter suite for bands. It consists of:

- a **stage display** (Linux kiosk, foot switches, master of the set position),
- a **management desktop app** (Windows, macOS, Linux) for songs, pages, sets and shows,
- **tablet and phone views** that follow the stage position,
- **invisible Git-based sync**: band members never see Git terms; the app handles it.

Everything works offline. The stage display needs no network at all.

> Status: **Windows beta** (0.1.0-beta.1). Other platforms (macOS, Linux) and the stage display
> are not yet released. Interfaces and data formats can still change.

## Repository layout

| Path | Content |
| --- | --- |
| `crates/` | Rust libraries: domain model, SQLite store, band repository format, Git sync, live state machine, protocol, backup |
| `services/stage-server/` | Stage server (authoritative performance state, WebSocket protocol) |
| `apps/management-desktop/` | Tauri + React management app |
| `apps/stage-view/` | Browser-based stage and client view |
| `packages/` | Shared TypeScript packages: contracts, renderer, page editor |
| `tests/` | Resilience tests and synthetic fixtures (no real song data) |
| `docs/user-guide/` | User guide (English) |

## Building

Requirements: Rust (stable, edition 2024), Node.js 24 or newer, and the Tauri prerequisites for
your platform when building the desktop app.

```sh
npm ci
rustup target add wasm32-unknown-unknown
node scripts/check.mjs          # format, lint, type check and all tests
```

Tests use synthetic data only. Some tests that talk to a Git host are opt-in and need a host of
your own, configured through environment variables.

## Building the installer

```sh
npm ci
npm run tauri -w @cs/management-desktop -- build --bundles nsis
```

The installer is written to `target/release/bundle/nsis/`.

## Roadmap

Centerstage is built in milestones. Dates are not promised; the order may change with feedback
from the beta.

| Stage | What it brings | Status |
| --- | --- | --- |
| Foundation | Data model, storage, crash-safe saving | done |
| Stage display | Teleprompter for the stage: song/page view, foot switch, restores the exact position after a power cut | done (not part of this beta's downloads) |
| Management app | Songs, arrangements, pages (text, ChordPro, PDF, free layout), sets and shows, members and their own versions, desktop teleprompter | done – in this beta |
| Band sharing | Share a band with all members through git.neuf.wtf or GitHub, invites, automatic sync, "Review changes" | done – in this beta |
| **Windows beta** | First public test with a small group of testers; feedback via GitHub Issues | **now** |
| Live system | Stage display as the band's master: phones and tablets follow the current song and page, pairing and permissions, remote page turning | next |
| Musician views in the browser | Personal and minimal views, set lists, own PDFs, offline copies for the gig | planned |
| Mobile apps | iPad/iPhone and Android apps with the band's data and a standalone mode | planned |
| Release quality | Installers for Windows, macOS and Linux, signed builds, updates, stage-PC installer, backups, long-run tests | planned |
| Extras | Hardware foot switches, MIDI/OSC and other integrations | later |

## Documentation

Start with the [user guide](docs/user-guide/README.md).

## Security

Please report security problems privately with **Report a vulnerability** on the Security tab of
this repository, not in a public issue.

## License

MIT, see [LICENSE](LICENSE). Copyright (c) 2026 Andreas Neuf. Licenses of third-party components
are listed in `THIRD-PARTY-NOTICES.md`.
