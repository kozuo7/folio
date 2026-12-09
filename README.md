<div align="center">
  <img src="src-tauri/icons/128x128.png" width="92" alt="Folio app icon" />
  <h1>Folio</h1>
  <p>A local-first academic planner for Fedora, with a companion CLI.</p>
</div>

Folio turns a Canvas calendar export into a desktop agenda. See deadlines,
track work locally, and add personal tasks without another account. The
desktop app and CLI use the same Rust core and SQLite database.

![Folio's Overview showing synthetic coursework](docs/media/overview.png)

[See the weekly calendar](docs/media/calendar.png)

## What it does

- **Preview before importing.** Drop in a Canvas `.ics` export and inspect additions, changes, and skipped entries before saving.
- **Reimport without losing progress.** Moved deadlines update existing items. Local completion survives, and items absent from a newer export are flagged instead of deleted.
- **Plan in the desktop app or terminal.** Track work, add tasks, filter courses, and view the week. CLI writes appear in the open desktop app; supported local changes can be undone.
- **Keep class data on the machine.** Folio runs without an account or a network connection. Marking work done here does not submit it to Canvas.

## Build and run

Tested on Fedora KDE. The project's rootless Podman build uses the pinned Fedora base in `tools/build.Containerfile`. The first source build downloads dependencies; the running app works offline.

```bash
scripts/in-container.sh npm ci
scripts/in-container.sh cargo build --release -p folio-cli
scripts/in-container.sh npx --no-install tauri build --no-bundle
./target/release/folio-desktop
```

For an RPM, replace `--no-bundle` with `--bundles rpm`. The package includes the desktop launcher and CLI. No prebuilt package is published here.

Open **Import .ics**, choose a term, and preview `fixtures/canvas-fall-2026.ics` to try the app with synthetic data. To keep a demo separate from your own data, start the app and CLI with the same custom `FOLIO_DATA_DIR`.

## CLI example

```bash
folio overview --json
folio assignments --overdue --json
folio task create --title "Review lab notes" --due 2027-01-22 --json
folio undo CHANGE_ID
```

The CLI can be used directly or from an assistant with authorized local shell access. No assistant account or API key is required by Folio. Write commands support `--dry-run` where listed in `--help`.

## Under the hood

| Area | Implementation |
| --- | --- |
| Desktop UI | Tauri, React, TypeScript |
| Shared rules and storage | Rust, SQLite |
| Calendar import | Transactional preview and apply, with stable per-term IDs |
| CLI | Structured JSON, change log, dry runs and undo |

```bash
scripts/in-container.sh cargo test --workspace --exclude folio-desktop
scripts/cli-test.sh
scripts/in-container.sh scripts/smoke.sh
```

Tests use synthetic fixtures and a temporary data directory. Personal calendars, application data, and build outputs are not included.

**Current scope:** Manual `.ics` imports, Fedora-focused desktop support, and America/Chicago as the planner time zone. Live Canvas sync, notifications, cloud sync, and import undo are not implemented. The data path can be checked with `folio where`.

MIT licensed. The app bundles Newsreader under the SIL Open Font License; see [the font notice](docs/NEWSREADER-LICENSE.txt).
