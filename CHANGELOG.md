# Changelog

## 0.1.3

- Projects collect undated ideas, fixes, research and next steps across semesters. Open them with Ctrl+7, search by text or tag, and archive or restore work.
- Promote an individual note to a linked all-day task with an explicit date. Duplicate promotion is blocked. Undo checks for later edits.
- The CLI adds project and note commands with JSON, filters, dry runs and live desktop refresh. `folio project next` reads the backlog without scheduling work.
- Schema 5 adds project storage and verifies the pre-upgrade backup. Read the [upgrade notes](README.md#upgrading-an-existing-planner) before starting the app.

## 0.1.2

- Overview shows the next four open personal appointments across terms, even when the first is weeks away. Today's appointments stay in Today.
- Today puts open items first. Overdue and upcoming work have short, expandable lists. A quiet week still shows the next deadline.
- The desktop view refreshes after CLI changes. The JSON overview adds `upcoming_appointments` while keeping the existing week and deadline fields.
- No new database migration from 0.1.1.

## 0.1.1

- Shopping categories now open collapsible sections with a reversible transition and responsive columns.
- Item alternatives replace prices instead of double-counting. Shopping section changes can be made through the CLI.
- Personal appointments support manual arrival check-in, completion, reopening, and undo. Imported calendar events are unchanged.
- A disposable preview seeds sample Shopping and appointment data.
- Schema 4 adds appointment arrival and Shopping section/swap data. Read the [upgrade notes](README.md#upgrading-an-existing-planner) before opening a live profile.
