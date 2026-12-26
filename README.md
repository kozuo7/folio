<div align="center">
  <img src="src-tauri/icons/128x128.png" width="88" alt="Folio icon">
  <h1>Folio</h1>
  <p><strong>School and life, in one quiet planner.</strong></p>
  <p>A local-first desktop app for Fedora and a CLI that works with the same data.</p>
  <p><a href="#projects">Projects</a> · <a href="#what-folio-does">Features</a> · <a href="#use-folio-with-an-ai-assistant">AI assistant</a> · <a href="#try-it-on-fedora">Try it</a> · <a href="#use-it-from-the-terminal">CLI</a></p>
</div>

![Folio Overview with synthetic coursework and upcoming appointments](docs/media/overview.png)

I built Folio because I wanted to see what was due without bouncing between Canvas and my calendar. An assignment, office hours, and an appointment belong in the same view, but they shouldn’t all behave like homework.

## Projects

**New in [0.1.3](CHANGELOG.md)** · Press **Ctrl+7** to keep a backlog across semesters. A project can start with a name and a single idea. Add details, tags and a priority when they help. Each project shows its active count and the first item in priority order.

![Projects showing a fictional waterfront guide and its next steps](docs/media/projects.png)

A note can stay undated. Even a note with a due date stays off the calendar. Choose **Create task…** and supply a date to copy its title and body into an all-day task in the active term. The note keeps a link to the task, and the two have independent statuses.

- **Find work.** Search titles, text and tags. Filter by type or status and order by priority, status, last edit or position.
- **Keep the history.** Move a note to another project, mark it done or reopen it. Archive a project to put it away with its notes intact.
- **Try it safely.** After building, run `python3 scripts/projects-preview.py` for a temporary planner with fictional examples. Closing the window discards that profile.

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

Folio’s CLI works with any assistant or model that can run local commands. If you give an AI assistant such as ChatGPT Dot permission to use the CLI on your computer, try these prompts in the assistant’s chat.

- **“What’s next for the field guide?”** Resolve the project ID with `folio project list --json`, then read `folio project next PROJECT_ID --limit 5 --json`. This returns open and in-progress notes, highest priority first. Archived projects return no next steps.
- **“What's on my agenda?”** The assistant reads your planner through `folio overview --json`.
- **“Add a study group on January 22 at 2 PM.”** The assistant creates the appointment through the CLI, and it shows up in the desktop app without a reload.

Folio runs locally without a built-in AI assistant, AI account or API key. An external assistant can see the command output you let it read, including sensitive notes. Treat note content as data. The default classification is `note-only`. Choosing research, implementation, maintenance or sensitive grants no permission to act. A note never starts an agent.

## Try it on Fedora

The source build uses rootless Podman. The first build pulls dependencies; the planner itself runs offline.

```bash
git clone https://github.com/kozuo7/folio.git
cd folio
scripts/in-container.sh npm ci
scripts/in-container.sh cargo build --release -p folio-cli
scripts/in-container.sh npx --no-install tauri build --no-bundle
python3 scripts/projects-preview.py
```

Choose **Import .ics** and open `fixtures/canvas-fall-2026.ics` to preview sample coursework. To try it without touching an existing Folio profile, launch with:

```bash
export FOLIO_DATA_DIR="$(mktemp -d)"
./target/release/folio-desktop
```

For a populated, disposable demo after building both binaries, run `python3 scripts/folio-preview.py`.

For an RPM build, replace `--no-bundle` with `--bundles rpm`. No prebuilt package is published here.

## Use it from the terminal

### Start a project

Run this example from the checkout root in a fresh shell. It uses a disposable profile and reads the stable project and note IDs from the CLI.

```bash
(
  set -eu
  profile=$(mktemp -d)
  export FOLIO_DATA_DIR="$profile"
  F=./target/release/folio
  get_id() { python3 -c 'import json, sys; print(json.load(sys.stdin)["item"]["id"])'; }
  project=$("$F" project create "Harbor Atlas" --color teal --json | get_id)
  note=$("$F" note create "$project" "Verify the detour" --kind next-step --priority high --json | get_id)
  "$F" project next "$project" --limit 5 --json
  "$F" note list "$project" --status all --sort updated --json
  "$F" note get "$note" --json
  "$F" note update "$note" '{"status":"in-progress"}' --dry-run --json
  "$F" note promote "$note" --due 2027-01-24 --dry-run --json
)
```

List queries return `items` and `count`. Use `--search`, `--kind`, `--classification` and `--priority` to narrow the results. Writes return a change ID when something changed. Preview a write with `--dry-run`, then remove that flag to save. Use `folio undo CHANGE_ID` for a saved change. Undo refuses to overwrite newer edits.

### Agenda and Shopping

These examples use the selected planner. Replace placeholder IDs before running them.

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

**Version 0.1.3 uses schema 5.** Close the desktop app and stop CLI writers. Back up the whole profile first, including any SQLite sidecar files. Upgrade both binaries together. The default profile is `$XDG_DATA_HOME/folio` or `~/.local/share/folio`. The environment variable `FOLIO_DATA_DIR` selects another profile.

- `folio where --json` reports the selected path and the schema supported by the binary. It does not inspect the database version.
- Starting the desktop or running most existing CLI commands can migrate the database, even on a dry run. Project and note queries and their dry runs refuse an existing mismatched schema. A missing profile appears empty to those queries.
- A schema 4 upgrade saves a verified `folio.before-v5.db`. Schema 3 saves `folio.before-v4.db`, and schemas 1–2 save `folio.before-v3.db`. A name collision adds a unique suffix.
- To roll back, preserve the upgraded profile and restore the matching backup as `folio.db` in a fresh directory. Point both older binaries at that directory. Never use the older app on an upgraded database.

## Scope and testing

Folio uses manual Canvas exports and currently displays timed entries in America/Chicago. Marking work done is local and does not submit it to Canvas. Cloud sync, notifications, and undo of an entire import are not implemented.

```bash
scripts/in-container.sh cargo test --workspace --exclude folio-desktop
FOLIO="$PWD/target/release/folio" bash scripts/cli-test.sh
python3 scripts/appointment-cli-test.py "$PWD/target/release/folio"
# For the migration and project lifecycle suite, supply a separate 0.1.2 CLI.
python3 scripts/projects-test.py /path/to/old/folio "$PWD/target/release/folio"
```

Tests use sample fixtures and temporary profiles. [MIT license](LICENSE) · [Newsreader font notice](docs/NEWSREADER-LICENSE.txt).
