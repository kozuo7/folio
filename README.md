<div align="center">
  <img src="src-tauri/icons/128x128.png" width="88" alt="Folio icon">
  <h1>Folio</h1>
  <p><strong>School and life, in one quiet planner.</strong></p>
  <p>A local-first desktop app for Fedora and a CLI that works with the same data.</p>
  <p><a href="#what-folio-does">Features</a> · <a href="#use-folio-with-an-ai-assistant">AI assistant</a> · <a href="#try-it-on-fedora">Try it</a> · <a href="#use-it-from-the-terminal">CLI</a></p>
</div>

![Folio Overview with synthetic coursework and upcoming appointments](docs/media/overview.png)

I built Folio because I wanted to see what was due without bouncing between Canvas and my calendar. An assignment, office hours, and an appointment belong in the same view, but they shouldn’t all behave like homework.

## New in 0.1.2

- Overview shows the next four open personal appointments across terms, even when the first is weeks away. Today's appointments stay in Today.
- Today puts open items first. Overdue and upcoming work have short, expandable lists. A quiet week still shows the next deadline.
- The desktop view refreshes after CLI changes. The JSON overview adds `upcoming_appointments` while keeping the existing week and deadline fields.
- No new database migration from 0.1.1.

## Previously in 0.1.1

- **Shopping drill-down.** Open a category to see collapsible sections. Rows animate into place and back, with reduced-motion support. Wider windows use side-by-side columns; compact windows stack them.
- **Upgrade Picks.** Link a standard item and an alternative so only the selected option counts in the estimate. Existing shopping lists aren’t reorganized automatically.
- **Appointment check-in.** Record arrival, see how early or late you were, and manually complete or reopen personal appointments from the app or CLI. Imported class events are unchanged.

## What Folio does

- **One agenda.** See coursework, class events, and personal appointments together. Personal appointments stay visible when you switch terms and never count as overdue homework.
- **Canvas imports you can review.** Preview a calendar export before applying it. Reimporting updates moved deadlines without wiping your completion history.
- **A separate shopping list.** Keep one To Buy list and a separate Bought history. Switch between List and animated category groups, read notes without opening the editor, and track estimates separately from actual spending.
- **Quiet settings.** Change the theme, manage semesters, or find advanced tools when you need them. Archive finished semesters; delete empty ones after a preview.

| Shopping | Settings |
| :---: | :---: |
| [![Grouped Shopping view with sample categories](docs/media/shopping.png)](docs/media/shopping.png) | [![Compact preferences panel](docs/media/settings.png)](docs/media/settings.png) |

<sub>All screenshots use synthetic data. <a href="docs/media/calendar.png">See the weekly calendar.</a></sub>

## Use Folio with an AI assistant

Ask from your assistant's chat, not from inside Folio. For example:

- **“What's on my agenda?”** The assistant reads your planner through `folio overview --json`.
- **“Add a study group on January 22 at 2 PM.”** The assistant creates the appointment through the CLI, and it shows up in the desktop app without a reload.

The assistant needs permission to run the Folio CLI on the computer that holds your planner. For example, a ChatGPT assistant with authorized access to that computer can run the same commands you'd run in a terminal. Folio doesn't embed a chatbot, require an AI API key, or upload your planner. An external assistant can see the command output you let it read.

## Try it on Fedora

The source build uses rootless Podman. The first build pulls dependencies; the planner itself runs offline.

```bash
git clone https://github.com/kozuo7/folio.git
cd folio
scripts/in-container.sh npm ci
scripts/in-container.sh cargo build --release -p folio-cli
scripts/in-container.sh npx --no-install tauri build --no-bundle
./target/release/folio-desktop
```

Choose **Import .ics** and open `fixtures/canvas-fall-2026.ics` to preview sample coursework. To try it without touching an existing Folio profile, launch with:

```bash
export FOLIO_DATA_DIR="$(mktemp -d)"
./target/release/folio-desktop
```

For a populated, disposable demo after building both binaries, run `python3 scripts/folio-preview.py`.

For an RPM build, replace `--no-bundle` with `--bundles rpm`. No prebuilt package is published here.

## Use it from the terminal

```bash
./target/release/folio overview --json
./target/release/folio appointment create --title "Study group" --date 2027-01-22 --time 14:00
./target/release/folio shopping category list --json
./target/release/folio shopping add "Spare USB-C cable" --category Tech --dry-run
./target/release/folio shopping category assign <item-id> Tech --json
./target/release/folio shopping update <item-id> '{"section":"Equipment"}' --dry-run
./target/release/folio appointment check-in <id> --dry-run
./target/release/folio appointment complete <id> --dry-run
./target/release/folio shopping totals --json
```

The Tauri/React desktop and Rust CLI share one local SQLite database. Supported CLI writes appear in the open app automatically and can be undone.

## Upgrading an existing planner

On first open, this build upgrades an existing planner to **schema 4**, including when a CLI command uses `--dry-run`. Try this version on a temporary profile first. For a schema 3 planner, Folio saves `folio.before-v4.db` before migration. For schema 1 or 2, it saves `folio.before-v3.db` before migrating through both steps. Keep the desktop and CLI on the same version; use the matching older build only with a pre-upgrade backup.

## Scope and testing

Folio uses manual Canvas exports and currently displays timed entries in America/Chicago. Marking work done is local and does not submit it to Canvas. Cloud sync, notifications, and undo of an entire import are not implemented.

```bash
scripts/in-container.sh cargo test --workspace --exclude folio-desktop
FOLIO="$PWD/target/release/folio" bash scripts/cli-test.sh
python3 scripts/appointment-cli-test.py "$PWD/target/release/folio"
```

Tests use sample fixtures and temporary profiles. [MIT license](LICENSE) · [Newsreader font notice](docs/NEWSREADER-LICENSE.txt).
