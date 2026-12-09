import { useEffect, useState } from "react";
import { api, COURSE_COLORS, errorMessage, ITEM_TYPES, type Course, type Item } from "../api";
import { Appbar } from "../components/Appbar";
import { ItemDetail } from "../components/ItemDetail";
import { IconPlus } from "../components/Icons";
import { shortDate, TYPE_LABEL } from "../lib/format";
import { useApp } from "../state";

export function CoursesView() {
  const { semester, semesterName, version, toast, refresh, navigate, pickFile } = useApp();
  const [courses, setCourses] = useState<Course[] | null>(null);
  const [needs, setNeeds] = useState<Item[]>([]);
  const [selected, setSelected] = useState<Item | null>(null);
  const [adding, setAdding] = useState(false);
  const [newName, setNewName] = useState("");
  const [newCode, setNewCode] = useState("");

  useEffect(() => {
    let live = true;
    Promise.all([api.courses(semester), api.listItems({ semester, kinds: ["assignment"] })])
      .then(([c, items]) => {
        if (!live) return;
        setCourses(c);
        setNeeds(items.filter((i) => i.type_unclear || !i.course));
      })
      .catch((e) => toast({ text: errorMessage(e), tone: "error" }));
    return () => {
      live = false;
    };
  }, [semester, version, toast]);

  const save = async (fn: () => Promise<unknown>) => {
    try {
      await fn();
      refresh();
    } catch (e) {
      toast({ text: errorMessage(e), tone: "error" });
    }
  };

  if (!courses) return <div className="page" />;
  const empty = courses.length === 0 && needs.length === 0;

  return (
    <div className={"page" + (selected ? " has-pane" : "")}>
      <Appbar label="Courses" context={<p className="stamp">{semesterName}</p>}>
        {!empty && (
          <button className={"tb-btn icon" + (adding ? " on" : "")} onClick={() => setAdding((a) => !a)} aria-label="Course" aria-expanded={adding} title="Add a course">
            <IconPlus />
          </button>
        )}
      </Appbar>

      <div className="page-body">
      <section className="content">
        <header className="page-head">
          <h1 className="page-title">Courses</h1>
          {!empty && (
            <p className="page-sub page-intro">
              Canvas adds a course label in brackets to each title, like “Lab 4 [BIO 210]”. Each label becomes a course here. Rename it, give it a short code, or merge two labels that mean the same course. Your changes survive reimports.
            </p>
          )}
        </header>

        {adding && (
          <form
            className="inline-form inset-form"
            onSubmit={(e) => {
              e.preventDefault();
              save(async () => {
                await api.createCourse(semester, newName, newCode);
                setNewName("");
                setNewCode("");
                setAdding(false);
              });
            }}
          >
            <input value={newCode} onChange={(e) => setNewCode(e.target.value)} placeholder="Code (optional)" aria-label="Course code" maxLength={24} className="num code-input" />
            <input value={newName} onChange={(e) => setNewName(e.target.value)} placeholder="Course name" aria-label="Course name" maxLength={200} autoFocus required />
            <button className="btn primary small" type="submit">
              Add
            </button>
            <button className="btn small" type="button" onClick={() => setAdding(false)}>
              Cancel
            </button>
          </form>
        )}

        {empty ? (
          <div className="dropzone" data-testid="empty-no-calendar">
            <p className="drop-title">No courses in {semesterName} yet.</p>
            <p className="muted">Courses are created from the [course] labels in a Canvas export. You can also add one by hand for personal tasks.</p>
            <div className="drop-actions">
              <button className="btn primary" onClick={pickFile}>
                Choose .ics
              </button>
              <button className="btn ghost" onClick={() => setAdding(true)}>
                Add a course
              </button>
            </div>
          </div>
        ) : (
          <section className="block" aria-labelledby="courses-h">
            <h2 id="courses-h" className="group-h">
              All courses <span className="group-count num">{courses.length}</span>
            </h2>
            <div className="course-table inset-list" role="table" aria-label="Courses">
              <div className="course-row head" role="row">
                <span role="columnheader">Mark</span>
                <span role="columnheader">Code</span>
                <span role="columnheader">Name</span>
                <span role="columnheader" className="num">Open</span>
                <span role="columnheader" className="num">Done</span>
                <span role="columnheader">Merge</span>
              </div>
              {courses.map((c) => (
                <div className="course-row" role="row" key={c.id}>
                  <span role="cell">
                    <select className={`color-select dot-${c.color}`} value={c.color} aria-label={`Color for ${c.name}`} onChange={(e) => save(() => api.updateCourse(c.id, { color: e.target.value }))}>
                      {COURSE_COLORS.map((col) => (
                        <option key={col} value={col}>
                          {col}
                        </option>
                      ))}
                    </select>
                  </span>
                  <span role="cell">
                    <InlineEdit value={c.code ?? ""} placeholder="Code" ariaLabel={`Code for ${c.name}`} onSave={(v) => save(() => api.updateCourse(c.id, { code: v }))} className="num" />
                  </span>
                  <span role="cell" className="course-name-cell">
                    <InlineEdit value={c.name} ariaLabel={`Name for ${c.name}`} onSave={(v) => save(() => api.updateCourse(c.id, { name: v }))} />
                    {c.labels.length > 0 && (
                      <span className="labels" title="Labels seen in imports">
                        {c.labels.map((l) => `[${l}]`).join("  ")}
                      </span>
                    )}
                  </span>
                  <span role="cell" className="num">
                    <button className="link-num" onClick={() => navigate("assignments", { course: c.id })} title="Show in Assignments">
                      {c.open_count}
                    </button>
                  </span>
                  <span role="cell" className="num muted">
                    {c.done_count}
                  </span>
                  <span role="cell">
                    <select
                      value=""
                      aria-label={`Merge ${c.name} into another course`}
                      onChange={(e) => {
                        const into = e.target.value;
                        if (!into) return;
                        const target = courses.find((x) => x.id === into);
                        if (window.confirm(`Merge “${c.name}” into “${target?.name}”? Its labels and items move over.`)) save(() => api.mergeCourse(c.id, into));
                      }}
                    >
                      <option value="">—</option>
                      {courses
                        .filter((x) => x.id !== c.id)
                        .map((x) => (
                          <option key={x.id} value={x.id}>
                            into {x.code || x.name}
                          </option>
                        ))}
                    </select>
                  </span>
                </div>
              ))}
            </div>
          </section>
        )}

        {needs.length > 0 && (
          <section className="block" aria-labelledby="needs-h">
            <h2 id="needs-h" className="group-h is-warn">
              Needs a label <span className="group-count num">{needs.length}</span>
            </h2>
            <p className="muted block-intro">These imported items had no [course] label or a title that fits more than one type. Folio left them unset instead of guessing.</p>
            <ul className="needs inset-list">
              {needs.map((i) => (
                <li key={i.id} className={"needs-row" + (selected?.id === i.id ? " is-selected" : "")}>
                  <button className="needs-title" onClick={() => setSelected(i)}>
                    <span className="ellipsis">{i.title}</span>
                    <span className="muted num">{shortDate(i.due_date)}</span>
                  </button>
                  <select value={i.course?.id ?? ""} aria-label={`Course for ${i.title}`} onChange={(e) => save(() => api.updateItem(i.id, { course_id: e.target.value }))} className={!i.course ? "unset" : ""}>
                    <option value="">No course</option>
                    {courses.map((c) => (
                      <option key={c.id} value={c.id}>
                        {c.code || c.name}
                      </option>
                    ))}
                  </select>
                  <select value={i.type ?? ""} aria-label={`Type for ${i.title}`} onChange={(e) => save(() => api.updateItem(i.id, { item_type: e.target.value }))} className={i.type_unclear ? "unset" : ""}>
                    <option value="">Type unclear</option>
                    {ITEM_TYPES.map((t) => (
                      <option key={t} value={t}>
                        {TYPE_LABEL[t]}
                      </option>
                    ))}
                  </select>
                </li>
              ))}
            </ul>
          </section>
        )}
      </section>

      {selected && (
        <aside className="inspector" aria-label="Details">
          <ItemDetail item={selected} onClose={() => setSelected(null)} />
        </aside>
      )}
      </div>
    </div>
  );
}

function InlineEdit({ value, onSave, placeholder, ariaLabel, className }: { value: string; onSave: (v: string) => void; placeholder?: string; ariaLabel: string; className?: string }) {
  const [v, setV] = useState(value);
  useEffect(() => setV(value), [value]);
  return (
    <input
      className={"inline-edit " + (className ?? "")}
      value={v}
      placeholder={placeholder}
      aria-label={ariaLabel}
      onChange={(e) => setV(e.target.value)}
      onBlur={() => v !== value && onSave(v)}
      onKeyDown={(e) => {
        if (e.key === "Enter") (e.target as HTMLInputElement).blur();
        if (e.key === "Escape") {
          setV(value);
          (e.target as HTMLInputElement).blur();
        }
      }}
    />
  );
}
