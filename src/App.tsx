import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, errorMessage, type Boot, type Item } from "./api";
import { Ctx, type AppCtx, type PendingFile, type Toast, type View } from "./state";
import { Sidebar } from "./components/Sidebar";
import { CommandPalette } from "./components/CommandPalette";
import { TaskEditor } from "./components/TaskEditor";
import { Toasts } from "./components/Toasts";
import { OverviewView } from "./views/Overview";
import { AssignmentsView } from "./views/Assignments";
import { CalendarView } from "./views/Calendar";
import { CoursesView } from "./views/Courses";
import { ProjectsView } from "./views/Projects";
import { ShoppingView } from "./views/Shopping";
import { SettingsView } from "./views/Settings";
import { ImportView } from "./views/Import";

const MAX_FILE = 10 * 1024 * 1024;

function applyTheme(theme: string) {
  const dark = theme === "dark" || (theme === "system" && window.matchMedia("(prefers-color-scheme: dark)").matches);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
}

export default function App() {
  const [boot, setBoot] = useState<Boot | null>(null);
  const [bootError, setBootError] = useState<string | null>(null);
  const [version, setVersion] = useState(0);
  const [settingsOpen,setSettingsOpen]=useState(false);
  const settingsReturn=useRef<HTMLElement|null>(null);
  const [view, setView] = useState<View>("overview");
  const [navOpts, setNavOpts] = useState<AppCtx["navOpts"]>({ nonce: 0 });
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [editor, setEditor] = useState<{ item: Item | null; defaults?: Partial<{ due_date: string; course_id: string }> } | null>(null);
  const [pendingFile, setPendingFile] = useState<PendingFile>(null);
  const [dragging, setDragging] = useState(false);
  const fileInput = useRef<HTMLInputElement>(null);
  const lastSeenChange = useRef<number>(0);
  const toastId = useRef(1);

  const reloadBoot = useCallback(async () => {
    try {
      const b = await api.appState();
      setBoot(b);
      applyTheme(b.settings.theme);
    } catch (e) {
      setBootError(errorMessage(e));
    }
  }, []);

  useEffect(() => {
    reloadBoot();
    api.recentChanges(1).then((c) => (lastSeenChange.current = c[0]?.id ?? 0)).catch(() => {});
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const onScheme = () => setBoot((b) => (b && applyTheme(b.settings.theme), b));
    mq.addEventListener("change", onScheme);
    // Day rollover / "in 3 h" freshness.
    const tick = window.setInterval(() => {
      reloadBoot();
      setVersion((v) => v + 1);
    }, 60_000);
    return () => {
      mq.removeEventListener("change", onScheme);
      window.clearInterval(tick);
    };
  }, [reloadBoot]);

  const toast = useCallback((t: Omit<Toast, "id">) => {
    const id = toastId.current++;
    setToasts((ts) => [...ts.slice(-1), { ...t, id }]);
    window.setTimeout(() => setToasts((ts) => ts.filter((x) => x.id !== id)), t.undo ? 7000 : 4500);
  }, []);

  // Live updates: the Rust side emits folio://changed whenever SQLite's data_version moves
  // (including writes from the `folio` CLI). Refresh views and surface CLI changes quietly.
  useEffect(() => {
    const un = listen<number>("folio://changed", async () => {
      setVersion((v) => v + 1);
      reloadBoot();
      try {
        const recent = await api.recentChanges(10);
        const fresh = recent.filter((c) => c.id > lastSeenChange.current).reverse();
        if (recent[0]) lastSeenChange.current = Math.max(lastSeenChange.current, recent[0].id);
        for (const c of fresh.filter((c) => c.actor === "cli")) toast({ text: `From the command line: ${c.summary}` });
      } catch {
        /* ignore */
      }
    });
    return () => {
      un.then((f) => f());
    };
  }, [reloadBoot, toast]);

  const refresh = useCallback(() => setVersion((v) => v + 1), []);

  const navigate = useCallback<AppCtx["navigate"]>((v, opts) => {
    if(v==="settings"){settingsReturn.current=document.activeElement as HTMLElement;setSettingsOpen(true);return;}
    setView(v);
    setNavOpts((o) => ({ ...(opts ?? {}), nonce: o.nonce + 1 }));
  }, []);

  const setSemester = useCallback(
    async (id: string) => {
      await api.setSetting("active_semester", id);
      await reloadBoot();
      refresh();
    },
    [reloadBoot, refresh],
  );

  const toggleItem = useCallback(
    async (item: Item) => {
      try {
        const done = item.status === "done";
        const r = done ? await api.reopen(item.id) : await api.complete(item.id);
        lastSeenChange.current = Math.max(lastSeenChange.current, r.change_id ?? 0);
        refresh();
        const cid = r.change_id;
        toast({
          text: done ? `Reopened “${item.title}”` : `Marked done: “${item.title}”`,
          undo: cid
            ? async () => {
                const u = await api.undo(cid);
                lastSeenChange.current = Math.max(lastSeenChange.current, u.change_id ?? 0);
                refresh();
              }
            : undefined,
        });
      } catch (e) {
        toast({ text: errorMessage(e), tone: "error" });
      }
    },
    [refresh, toast],
  );

  const readFile = useCallback(
    async (f: File) => {
      if (!/\.ics$/i.test(f.name) && f.type !== "text/calendar") {
        toast({ text: "That isn't an .ics calendar file.", tone: "error" });
        return;
      }
      if (f.size > MAX_FILE) {
        toast({ text: "That file is larger than 10 MB.", tone: "error" });
        return;
      }
      const content = await f.text();
      setPendingFile({ name: f.name, content });
      navigate("import");
    },
    [navigate, toast],
  );

  const pickFile = useCallback(() => fileInput.current?.click(), []);

  // Window-wide drag and drop of a .ics file.
  useEffect(() => {
    let depth = 0;
    const hasFiles = (e: DragEvent) => Array.from(e.dataTransfer?.types ?? []).includes("Files");
    const enter = (e: DragEvent) => {
      if (!hasFiles(e)) return;
      e.preventDefault();
      depth++;
      setDragging(true);
    };
    const over = (e: DragEvent) => {
      if (hasFiles(e)) e.preventDefault();
    };
    const leave = (e: DragEvent) => {
      if (!hasFiles(e)) return;
      depth = Math.max(0, depth - 1);
      if (depth === 0) setDragging(false);
    };
    const drop = (e: DragEvent) => {
      if (!hasFiles(e)) return;
      e.preventDefault();
      depth = 0;
      setDragging(false);
      const f = e.dataTransfer?.files?.[0];
      if (f) readFile(f);
    };
    window.addEventListener("dragenter", enter);
    window.addEventListener("dragover", over);
    window.addEventListener("dragleave", leave);
    window.addEventListener("drop", drop);
    return () => {
      window.removeEventListener("dragenter", enter);
      window.removeEventListener("dragover", over);
      window.removeEventListener("dragleave", leave);
      window.removeEventListener("drop", drop);
    };
  }, [readFile]);

  // Global shortcuts.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if(settingsOpen || document.querySelector(".project-editor[open]"))return;
      const mod = e.ctrlKey || e.metaKey;
      if (mod && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setPaletteOpen((o) => !o);
      } else if (mod && e.key.toLowerCase() === "f") {
        e.preventDefault();
        setPaletteOpen(false);
        navigate("assignments", { focusSearch: true });
      } else if (mod && e.key.toLowerCase() === "n") {
        e.preventDefault();
        setEditor({ item: null });
      } else if (mod && e.key.toLowerCase() === "i") {
        e.preventDefault();
        navigate("import");
      } else if (mod && !e.shiftKey && /^[1-7]$/.test(e.key)) {
        e.preventDefault();
        navigate((["overview", "assignments", "calendar", "courses", "settings", "shopping", "projects"] as View[])[Number(e.key) - 1]);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [navigate,settingsOpen]);

  const ctx = useMemo<AppCtx | null>(() => {
    if (!boot) return null;
    const sem = boot.semesters.find((s) => s.active) ?? boot.semesters[0];
    return {
      boot,
      semester: sem.id,
      semesterName: sem.name,
      version,
      view,
      navigate,
      navOpts,
      setSemester,
      refresh,
      reloadBoot,
      toast,
      toggleItem,
      openTaskEditor: (item, defaults) => setEditor({ item, defaults }),
      openImport: (file) => {
        if (file) setPendingFile(file);
        navigate("import");
      },
      pendingFile,
      clearPendingFile: () => setPendingFile(null),
      pickFile,
    };
  }, [boot, version, view, navigate, navOpts, setSemester, refresh, reloadBoot, toast, toggleItem, pendingFile, pickFile]);

  if (bootError) {
    return (
      <div className="fatal">
        <p className="wordmark">folio<span>.</span></p>
        <p>Folio couldn't open its planner database.</p>
        <pre>{bootError}</pre>
      </div>
    );
  }
  if (!ctx) return <div className="boot" />;

  return (
    <Ctx.Provider value={ctx}>
      <div className="app">
        <Sidebar onOpenPalette={() => setPaletteOpen(true)} />
        <main className="main" id="main">
          <div className="view-enter" key={view}>
            {view === "overview" && <OverviewView />}
            {view === "assignments" && <AssignmentsView />}
            {view === "calendar" && <CalendarView />}
            {view === "courses" && <CoursesView />}

            {view === "projects" && <ProjectsView />}
            {view === "shopping" && <ShoppingView />}
            {view === "import" && <ImportView />}
          </div>
        </main>
      </div>
      <input
        ref={fileInput}
        type="file"
        accept=".ics,text/calendar"
        className="visually-hidden"
        tabIndex={-1}
        aria-hidden="true"
        data-testid="file-input"
        onChange={(e) => {
          const f = e.target.files?.[0];
          if (f) readFile(f);
          e.target.value = "";
        }}
      />
      {settingsOpen && <SettingsView onClose={()=>{setSettingsOpen(false);requestAnimationFrame(()=>{const target=settingsReturn.current;if(target?.isConnected)target.focus();else document.querySelector<HTMLElement>('[title="Settings (Ctrl+5)"]')?.focus()})}} />}
      {paletteOpen && <CommandPalette onClose={() => setPaletteOpen(false)} />}
      {editor && <TaskEditor item={editor.item} defaults={editor.defaults} onClose={() => setEditor(null)} />}
      {dragging && (
        <div className="drop-overlay" aria-live="polite">
          <div>
            <p className="stamp">Import</p>
            <p>Drop to preview this calendar for {ctx.semesterName}</p>
          </div>
        </div>
      )}
      <Toasts toasts={toasts} onDismiss={(id) => setToasts((ts) => ts.filter((t) => t.id !== id))} />
    </Ctx.Provider>
  );
}
