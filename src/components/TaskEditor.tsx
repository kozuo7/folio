import { useEffect, useRef, useState } from "react";
import { api, errorMessage, type Course, type Item } from "../api";
import { addDays } from "../lib/format";
import { useApp } from "../state";

/** Create or edit a personal task. Validation lives in the Rust core; errors are shown inline. */
export function TaskEditor({
  item,
  defaults,
  onClose,
}: {
  item: Item | null;
  defaults?: Partial<{ due_date: string; course_id: string }>;
  onClose: () => void;
}) {
  const { semester, semesterName, boot, refresh, toast } = useApp();
  const [title, setTitle] = useState(item?.title ?? "");
  const [due, setDue] = useState(item?.due_date ?? defaults?.due_date ?? boot.today);
  const [time, setTime] = useState(item?.due_time ?? "");
  const [course, setCourse] = useState(item?.course?.id ?? defaults?.course_id ?? "");
  const [notes, setNotes] = useState(item?.notes ?? "");
  const [courses, setCourses] = useState<Course[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const titleRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    titleRef.current?.focus();
    api.courses(item?.semester_id ?? semester).then(setCourses).catch(() => {});
  }, [item, semester]);

  const save = async () => {
    setBusy(true);
    setError(null);
    try {
      if (item) {
        await api.updateItem(item.id, { title, due_date: due, due_time: time, course_id: course, notes });
        toast({ text: `Saved “${title.trim()}”` });
      } else {
        const r = await api.createTask({ semester, title, due_date: due, due_time: time || null, course_id: course || null, notes: notes || null });
        const cid = r.change_id;
        toast({
          text: `Added “${r.item.title}”`,
          undo: cid
            ? async () => {
                await api.undo(cid);
                refresh();
              }
            : undefined,
        });
      }
      refresh();
      onClose();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  const quick = [
    ["Today", boot.today],
    ["Tomorrow", addDays(boot.today, 1)],
    ["In a week", addDays(boot.today, 7)],
  ] as const;

  return (
    <div className="scrim sheet-scrim" onMouseDown={onClose}>
      <form
        className="sheet"
        role="dialog"
        aria-modal="true"
        aria-labelledby="task-editor-title"
        onMouseDown={(e) => e.stopPropagation()}
        onSubmit={(e) => {
          e.preventDefault();
          save();
        }}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            e.preventDefault();
            onClose();
          }
          if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
            e.preventDefault();
            save();
          }
        }}
      >
        <header className="sheet-head">
          <h2 id="task-editor-title" className="sheet-title">
            {item ? "Edit task" : "New task"}
          </h2>
          <p className="sheet-sub">{item ? item.title : `Personal task in ${semesterName}`}</p>
        </header>
        <label className="field">
          <span>Title</span>
          <input ref={titleRef} value={title} onChange={(e) => setTitle(e.target.value)} maxLength={200} placeholder="Study for the midterm" required data-testid="task-title" />
        </label>
        <div className="field-row">
          <label className="field">
            <span>Due date</span>
            <input value={due} onChange={(e) => setDue(e.target.value)} placeholder="YYYY-MM-DD" inputMode="numeric" pattern="\d{4}-\d{2}-\d{2}" className="num" data-testid="task-due" />
          </label>
          <label className="field">
            <span>Time (optional)</span>
            <input value={time} onChange={(e) => setTime(e.target.value)} placeholder="HH:MM, 24-hour" className="num" pattern="\d{1,2}:\d{2}" />
          </label>
        </div>
        <div className="chips" role="group" aria-label="Quick due dates">
          {quick.map(([label, d]) => (
            <button type="button" key={label} className={"chip" + (due === d ? " on" : "")} onClick={() => setDue(d)}>
              {label}
            </button>
          ))}
        </div>
        <label className="field">
          <span>Course</span>
          <select value={course} onChange={(e) => setCourse(e.target.value)}>
            <option value="">Personal (no course)</option>
            {courses.map((c) => (
              <option key={c.id} value={c.id}>
                {c.code ? `${c.code} — ${c.name}` : c.name}
              </option>
            ))}
          </select>
        </label>
        <label className="field">
          <span>Notes</span>
          <textarea value={notes} onChange={(e) => setNotes(e.target.value)} rows={3} maxLength={4000} />
        </label>
        {error && (
          <p className="form-error" role="alert">
            {error}
          </p>
        )}
        <footer className="sheet-foot">
          <span className="hint">
            <kbd>Ctrl</kbd> <kbd>Enter</kbd> to save
          </span>
          <button type="button" className="btn" onClick={onClose}>
            Cancel
          </button>
          <button type="submit" className="btn primary" disabled={busy} data-testid="task-save">
            {item ? "Save" : "Add task"}
          </button>
        </footer>
      </form>
    </div>
  );
}
