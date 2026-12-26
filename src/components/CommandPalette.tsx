import { useEffect, useMemo, useRef, useState } from "react";
import { api, type Item } from "../api";
import { useApp } from "../state";
import { courseLabel, shortDate } from "../lib/format";
import { IconSearch } from "./Icons";

type Cmd = { id: string; group: string; label: string; hint?: string; run: () => void };

export function CommandPalette({ onClose }: { onClose: () => void }) {
  const app = useApp();
  const [q, setQ] = useState("");
  const [sel, setSel] = useState(0);
  const [hits, setHits] = useState<Item[]>([]);
  const input = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLUListElement>(null);

  useEffect(() => input.current?.focus(), []);

  useEffect(() => {
    if (q.trim().length < 2) {
      setHits([]);
      return;
    }
    let live = true;
    api
      .listItems({ semester: app.semester, search: q.trim(), limit: 6 })
      .then((r) => live && setHits(r))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [q, app.semester]);

  const commands = useMemo<Cmd[]>(() => {
    const go = (v: Parameters<typeof app.navigate>[0], label: string, hint?: string): Cmd => ({
      id: "go-" + v,
      group: "Go to",
      label,
      hint,
      run: () => app.navigate(v),
    });
    const theme = app.boot.settings.theme;
    const nextTheme = document.documentElement.dataset.theme === "dark" ? "light" : "dark";
    return [
      go("overview", "Overview", "Ctrl 1"),
      go("assignments", "Assignments", "Ctrl 2"),
      go("calendar", "Calendar", "Ctrl 3"),
      go("courses", "Courses", "Ctrl 4"),
      go("settings", "Settings", "Ctrl 5"),
      go("shopping", "Shopping", "Ctrl 6"),
      go("projects", "Projects", "Ctrl 7"),
      { id: "new-task", group: "Actions", label: "New personal task", hint: "Ctrl N", run: () => app.openTaskEditor(null) },
      { id: "import", group: "Actions", label: "Import a Canvas .ics…", hint: "Ctrl I", run: () => app.navigate("import") },
      { id: "search", group: "Actions", label: "Search assignments", hint: "Ctrl F", run: () => app.navigate("assignments", { focusSearch: true }) },
      {
        id: "theme",
        group: "Actions",
        label: `Switch to ${nextTheme} theme`,
        hint: theme === "system" ? "now: system" : undefined,
        run: async () => {
          await api.setSetting("theme", nextTheme);
          app.reloadBoot();
        },
      },
      ...app.boot.semesters.filter(s=>!s.archived)
        .filter((s) => s.id !== app.semester)
        .map<Cmd>((s) => ({ id: "term-" + s.id, group: "Terms", label: `Switch to ${s.name}`, run: () => app.setSemester(s.id) })),
    ];
  }, [app]);

  const filtered = useMemo(() => {
    const t = q.trim().toLowerCase();
    const cmds = t ? commands.filter((c) => c.label.toLowerCase().includes(t) || c.group.toLowerCase().includes(t)) : commands;
    const items: Cmd[] = hits.map((i) => ({
      id: "item-" + i.id,
      group: "Assignments",
      label: i.title,
      hint: `${courseLabel(i.course)} · ${shortDate(i.due_date)}`,
      run: () => app.navigate("assignments", { selectId: i.id }),
    }));
    return [...cmds, ...items];
  }, [q, commands, hits, app]);

  useEffect(() => setSel(0), [q]);
  useEffect(() => {
    listRef.current?.querySelector<HTMLElement>(`[data-index="${sel}"]`)?.scrollIntoView({ block: "nearest" });
  }, [sel]);

  const run = (c: Cmd | undefined) => {
    if (!c) return;
    onClose();
    c.run();
  };

  let lastGroup = "";
  return (
    <div className="scrim" onMouseDown={onClose}>
      <div
        className="palette"
        role="dialog"
        aria-modal="true"
        aria-label="Commands"
        onMouseDown={(e) => e.stopPropagation()}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            e.preventDefault();
            onClose();
          } else if (e.key === "ArrowDown") {
            e.preventDefault();
            setSel((s) => Math.min(filtered.length - 1, s + 1));
          } else if (e.key === "ArrowUp") {
            e.preventDefault();
            setSel((s) => Math.max(0, s - 1));
          } else if (e.key === "Enter") {
            e.preventDefault();
            run(filtered[sel]);
          }
        }}
      >
        <div className="palette-input">
          <IconSearch />
          <input
            ref={input}
            value={q}
            onChange={(e) => setQ(e.target.value)}
            placeholder="Go to, do, or find an assignment…"
            aria-label="Command or search"
            aria-controls="palette-list"
            aria-activedescendant={filtered[sel] ? `cmd-${filtered[sel].id}` : undefined}
          />
          <kbd>Esc</kbd>
        </div>
        <ul className="palette-list" id="palette-list" role="listbox" ref={listRef}>
          {filtered.length === 0 && <li className="palette-empty">No matches.</li>}
          {filtered.map((c, i) => {
            const header = c.group !== lastGroup ? c.group : null;
            lastGroup = c.group;
            return (
              <li key={c.id} role="presentation">
                {header && <div className="palette-group stamp">{header}</div>}
                <div
                  id={`cmd-${c.id}`}
                  role="option"
                  data-index={i}
                  aria-selected={i === sel}
                  className={"palette-item" + (i === sel ? " active" : "")}
                  onMouseMove={() => setSel(i)}
                  onClick={() => run(c)}
                >
                  <span className="grow ellipsis">{c.label}</span>
                  {c.hint && <span className="palette-hint num">{c.hint}</span>}
                </div>
              </li>
            );
          })}
        </ul>
      </div>
    </div>
  );
}
