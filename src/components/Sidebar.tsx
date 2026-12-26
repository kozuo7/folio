import { useEffect, useRef, useState } from "react";
import { api, errorMessage } from "../api";
import { useApp, type View } from "../state";
import { IconFolder, IconCalendar, IconChevronDown, IconCourses, IconImport, IconList, IconOverview, IconSettings, IconCheck, IconPlus, IconSearch } from "./Icons";

const NAV: { id: View; label: string; icon: (p: { size?: number }) => JSX.Element; key: string }[] = [
  { id: "overview", label: "Overview", icon: IconOverview, key: "1" },
  { id: "assignments", label: "Assignments", icon: IconList, key: "2" },
  { id: "calendar", label: "Calendar", icon: IconCalendar, key: "3" },
  { id: "courses", label: "Courses", icon: IconCourses, key: "4" },
  { id: "shopping", label: "Shopping", icon: IconList, key: "6" },
  { id: "projects", label: "Projects", icon: IconFolder, key: "7" },
  { id: "settings", label: "Settings", icon: IconSettings, key: "5" },
];

export function Sidebar({ onOpenPalette }: { onOpenPalette: () => void }) {
  const { view, navigate } = useApp();
  return (
    <nav className="sidebar" aria-label="Primary">
      <div className="sidebar-head">
        <div className="wordmark" aria-label="folio">
          folio<span>.</span>
        </div>
      </div>
      <button className="kbd-hint sidebar-search" onClick={onOpenPalette} title="Commands (Ctrl+K)">
        <IconSearch size={14} />
        <span>Commands</span>
        <kbd>Ctrl</kbd>
        <kbd>K</kbd>
      </button>
      <SemesterSwitcher />
      <p className="sidebar-label" aria-hidden="true">
        Planner
      </p>
      <ul className="nav">
        {NAV.map((n) => (
          <li key={n.id}>
            <button
              className={"nav-item" + (view === n.id ? " active" : "")}
              aria-current={view === n.id ? "page" : undefined}
              onClick={() => navigate(n.id)}
              title={`${n.label} (Ctrl+${n.key})`}
            >
              <span className="nav-icon">
                <n.icon />
              </span>
              <span className="nav-label">{n.label}</span>
              <span className="nav-key" aria-hidden="true">
                Ctrl {n.key}
              </span>
            </button>
          </li>
        ))}
      </ul>
      <div className="sidebar-foot">
        <button className={"nav-item quiet" + (view === "import" ? " active" : "")} onClick={() => navigate("import")} title="Import a Canvas .ics export (Ctrl+I)">
          <span className="nav-icon">
            <IconImport />
          </span>
          <span className="nav-label">Import .ics</span>
        </button>
      </div>
    </nav>
  );
}

function SemesterSwitcher() {
  const { boot, semester, semesterName, setSemester, reloadBoot, toast } = useApp();
  const [open, setOpen] = useState(false);
  const [adding, setAdding] = useState(false);
  const [name, setName] = useState("");
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) setOpen(false);
    };
    const esc = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    window.addEventListener("mousedown", close);
    window.addEventListener("keydown", esc);
    return () => {
      window.removeEventListener("mousedown", close);
      window.removeEventListener("keydown", esc);
    };
  }, [open]);

  const add = async () => {
    if (!name.trim()) return;
    try {
      const s = await api.createSemester(name.trim());
      setName("");
      setAdding(false);
      await setSemester(s.id);
      await reloadBoot();
      setOpen(false);
    } catch (e) {
      toast({ text: errorMessage(e), tone: "error" });
    }
  };

  return (
    <div className="term" ref={ref}>
      <span className="stamp">Term</span>
      <button className="term-button" aria-haspopup="listbox" aria-expanded={open} onClick={() => setOpen((o) => !o)} data-testid="term-switcher">
        <span>{semesterName}</span>
        <IconChevronDown size={14} />
      </button>
      {open && (
        <div className="popover term-menu" role="listbox" aria-label="Terms">
          {boot.semesters.filter(s=>!s.archived).map((s) => (
            <button
              key={s.id}
              role="option"
              aria-selected={s.id === semester}
              className="menu-item"
              onClick={async () => {
                setOpen(false);
                await setSemester(s.id);
              }}
            >
              <span className="menu-check">{s.id === semester && <IconCheck size={14} />}</span>
              <span className="grow">{s.name}</span>
              <span className="menu-meta">{s.item_count || ""}</span>
            </button>
          ))}
          <div className="menu-rule" />
          {adding ? (
            <form
              className="menu-form"
              onSubmit={(e) => {
                e.preventDefault();
                add();
              }}
            >
              <input autoFocus value={name} onChange={(e) => setName(e.target.value)} placeholder="Summer 2027" aria-label="New term name" maxLength={60} />
              <button type="submit" className="btn small">
                Add
              </button>
            </form>
          ) : (
            <button className="menu-item" onClick={() => setAdding(true)}>
              <span className="menu-check">
                <IconPlus size={14} />
              </span>
              <span className="grow">New term…</span>
            </button>
          )}
        </div>
      )}
    </div>
  );
}
