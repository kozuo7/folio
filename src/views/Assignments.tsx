import { useEffect, useMemo, useRef, useState } from "react";
import { api, errorMessage, type Course, type Item } from "../api";
import { Agenda } from "../components/Agenda";
import { Appbar } from "../components/Appbar";
import { ItemDetail } from "../components/ItemDetail";
import { IconPlus, IconSearch } from "../components/Icons";
import { plural } from "../lib/format";
import { useApp } from "../state";

type Status = "open" | "done" | "all";
type Kind = "all" | "assignment" | "task";

export function AssignmentsView() {
  const { semester, semesterName, version, navOpts, boot, openTaskEditor, toast, pickFile } = useApp();
  const [q, setQ] = useState("");
  const [course, setCourse] = useState<string>(navOpts.course ?? "");
  const [status, setStatus] = useState<Status>("open");
  const [kind, setKind] = useState<Kind>("all");
  const [items, setItems] = useState<Item[] | null>(null);
  const [courses, setCourses] = useState<Course[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(navOpts.selectId ?? null);
  const [selectedItem, setSelectedItem] = useState<Item | null>(null);
  const search = useRef<HTMLInputElement>(null);
  // Rows toggled in place stay visible (struck through) until the filters change.
  const shown = useRef<{ key: string; ids: Set<string> }>({ key: "", ids: new Set() });

  useEffect(() => {
    if (navOpts.focusSearch) {
      search.current?.focus();
      search.current?.select();
    }
    if (navOpts.selectId) {
      setSelectedId(navOpts.selectId);
      setStatus("all");
    }
  }, [navOpts]);

  useEffect(() => {
    api.courses(semester).then(setCourses).catch(() => {});
  }, [semester, version]);

  useEffect(() => {
    let live = true;
    const key = [semester, q, course, status, kind].join("|");
    const t = window.setTimeout(() => {
      api
        .listItems({
          semester,
          search: q || null,
          course_id: course || null,
          kinds: kind === "all" ? [] : [kind],
        })
        .then((r) => {
          if (!live) return;
          const keep = shown.current.key === key ? shown.current.ids : new Set<string>();
          const visible = r.filter((i) => status === "all" || i.status === status || keep.has(i.id));
          shown.current = { key, ids: new Set(visible.map((i) => i.id)) };
          setItems(visible);
        })
        .catch((e) => toast({ text: errorMessage(e), tone: "error" }));
    }, q ? 90 : 0);
    return () => {
      live = false;
      window.clearTimeout(t);
    };
  }, [semester, version, q, course, status, kind, toast]);

  // Keep the selected item fresh (it may be filtered out of the list, e.g. after completing).
  useEffect(() => {
    if (!selectedId) {
      setSelectedItem(null);
      return;
    }
    const inList = items?.find((i) => i.id === selectedId);
    if (inList) setSelectedItem(inList);
    else
      api
        .listItems({ semester: "all", search: selectedId, kinds: ["assignment", "task", "event"], limit: 1 })
        .then((r) => setSelectedItem(r[0] ?? null))
        .catch(() => setSelectedItem(null));
  }, [selectedId, items, version]);

  const groups = useMemo(() => {
    const out: { date: string; items: Item[] }[] = [];
    for (const i of items ?? []) {
      const last = out[out.length - 1];
      if (last && last.date === i.due_date) last.items.push(i);
      else out.push({ date: i.due_date, items: [i] });
    }
    return out;
  }, [items]);

  const filtersOn = q || course || status !== "open" || kind !== "all";
  const total = items?.length ?? 0;

  return (
    <div className={"page" + (selectedItem ? " has-pane" : "")}>
      <Appbar label="Assignments" context={<p className="stamp">{semesterName}</p>}>
        <div className="tb-search-wrap" role="search">
          <label className="search tb-search">
            <IconSearch size={14} />
            <input
              ref={search}
              value={q}
              onChange={(e) => setQ(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape") {
                  setQ("");
                  (e.target as HTMLInputElement).blur();
                }
                if (e.key === "ArrowDown") {
                  e.preventDefault();
                  document.querySelector<HTMLElement>("li.row")?.focus();
                }
              }}
              placeholder="Search"
              aria-label="Search assignments"
              data-testid="search"
            />
            <kbd>Ctrl F</kbd>
          </label>
        </div>
        <button className="tb-btn icon" onClick={() => openTaskEditor(null, course && course !== "none" ? { course_id: course } : undefined)} title="New personal task (Ctrl+N)" aria-label="Add Task">
          <IconPlus />
        </button>
      </Appbar>

      <div className="page-body">
      <section className="content">
        <header className="page-head">
          <h1 className="page-title">Assignments</h1>
          <p className="page-sub list-meta num" aria-live="polite">
            {items === null ? "" : `${plural(total, "item")}${filtersOn ? " match" : ""}`}
          </p>
        </header>

        <div className="toolbar filter-bar" role="group" aria-label="Filters">
          <select value={course} onChange={(e) => setCourse(e.target.value)} aria-label="Filter by course" data-testid="course-filter">
            <option value="">All courses</option>
            {courses.map((c) => (
              <option key={c.id} value={c.id}>
                {c.code || c.name}
              </option>
            ))}
            <option value="none">No course</option>
          </select>
          <Segmented<Status>
            label="Status"
            value={status}
            onChange={setStatus}
            options={[
              ["open", "Open"],
              ["done", "Done"],
              ["all", "All"],
            ]}
          />
          <Segmented<Kind>
            label="Kind"
            value={kind}
            onChange={setKind}
            options={[
              ["all", "All"],
              ["assignment", "Canvas"],
              ["task", "Tasks"],
            ]}
          />
        </div>

        {items !== null && total === 0 ? (
          boot.semesters.find((s) => s.id === semester)?.item_count === 0 ? (
            <div className="dropzone" data-testid="empty-no-calendar">
              <p className="drop-title">No calendar imported for {semesterName}.</p>
              <p className="muted">Import a Canvas .ics export to see its assignments here.</p>
              <div className="drop-actions">
                <button className="btn primary" onClick={pickFile}>
                  Choose .ics
                </button>
              </div>
            </div>
          ) : (
            <div className="quiet-empty">
              <p className="quiet-title">{filtersOn ? "Nothing matches these filters." : "No open work in this term."}</p>
              {filtersOn && (
                <button
                  className="link-line"
                  onClick={() => {
                    setQ("");
                    setCourse("");
                    setStatus("open");
                    setKind("all");
                  }}
                >
                  Clear filters
                </button>
              )}
            </div>
          )
        ) : (
          <Agenda groups={groups} today={boot.today} selectedId={selectedId} onSelect={(i) => setSelectedId(i.id)} />
        )}

        {/* Former help rail, now a quiet footer so the list can use the full width. */}
        <footer className="page-foot" aria-label="Keyboard">
          <ul className="keys inline">
            <li>
              <kbd>Ctrl F</kbd> search
            </li>
            <li>
              <kbd>↑</kbd> <kbd>↓</kbd> move between rows
            </li>
            <li>
              <kbd>X</kbd> mark done or reopen
            </li>
            <li>
              <kbd>Enter</kbd> details
            </li>
            <li>
              <kbd>Ctrl N</kbd> new task
            </li>
          </ul>
          <p className="fineprint">Done is your own tracking in Folio. It never means the work was submitted to Canvas.</p>
        </footer>
      </section>

      {selectedItem && (
        <aside className="inspector" aria-label="Details">
          <ItemDetail item={selectedItem} onClose={() => setSelectedId(null)} />
        </aside>
      )}
      </div>
    </div>
  );
}

export function Segmented<T extends string>({
  label,
  value,
  onChange,
  options,
}: {
  label: string;
  value: T;
  onChange: (v: T) => void;
  options: [T, string][];
}) {
  return (
    <div className="segmented" role="radiogroup" aria-label={label}>
      {options.map(([v, l]) => (
        <button key={v} role="radio" aria-checked={value === v} className={value === v ? "on" : ""} onClick={() => onChange(v)}>
          {l}
        </button>
      ))}
    </div>
  );
}
