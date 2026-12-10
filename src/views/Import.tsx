import { useEffect, useMemo, useState } from "react";
import { api, errorMessage, type Candidate, type ImportPlan, type Issue } from "../api";
import { Appbar } from "../components/Appbar";
import { IconImport } from "../components/Icons";
import { displayFilename, plural, shortDate, time12, TYPE_LABEL } from "../lib/format";
import { useApp } from "../state";

const FIELD_LABEL: Record<string, string> = {
  due_date: "date",
  due_time: "time",
  all_day: "all-day",
  due_at: "time",
  title: "title",
  course_label: "course",
  notes: "notes",
  location: "location",
  type: "type",
  kind: "kind",
  ends_at: "end",
};

export function ImportView() {
  const { boot, semester, pendingFile, clearPendingFile, pickFile, navigate, refresh, toast, reloadBoot } = useApp();
  const [target, setTarget] = useState(semester);
  const [file, setFile] = useState<{ name: string; content: string } | null>(null);
  const [plan, setPlan] = useState<ImportPlan | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  // A file dropped anywhere / chosen in the picker arrives via context.
  useEffect(() => {
    if (pendingFile) {
      setFile(pendingFile);
      clearPendingFile();
    }
  }, [pendingFile, clearPendingFile]);

  useEffect(() => {
    if (!file) return;
    let live = true;
    setError(null);
    setPlan(null);
    api
      .previewImport(target, file.name, file.content)
      .then((p) => live && setPlan(p))
      .catch((e) => live && setError(errorMessage(e)));
    return () => {
      live = false;
    };
  }, [file, target]);

  const confirm = async () => {
    if (!file || !plan) return;
    setBusy(true);
    try {
      const out = await api.commitImport(target, file.name, file.content, plan.fingerprint);
      if (target !== semester) await api.setSetting("active_semester", target);
      await reloadBoot();
      refresh();
      toast({
        text: `Imported into ${plan.semester_name}: ${out.counts.add} new, ${out.counts.update} updated${out.counts.missing ? `, ${out.counts.missing} flagged` : ""}.`,
      });
      setFile(null);
      setPlan(null);
      navigate("overview");
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  const nothingToDo = plan && plan.counts.add === 0 && plan.counts.update === 0 && plan.counts.missing === 0;

  return (
    <div className="page import-view">
      <Appbar label="Import" context={<p className="stamp">Import</p>} />
      <div className="page-body">
      <section className="content">
        <header className="page-head">
          <h1 className="page-title">Canvas calendar</h1>
        </header>

        <div className="import-target form-group">
          <label htmlFor="import-term" className="setting-label">
            Import into
          </label>
          <select id="import-term" value={target} onChange={(e) => setTarget(e.target.value)} data-testid="import-term">
            {boot.semesters.filter(s=>!s.archived).map((s) => (
              <option key={s.id} value={s.id}>
                {s.name}
              </option>
            ))}
          </select>
          <span className="muted">Each term is kept separate. Reimporting a newer export updates items in place.</span>
        </div>

        {!file && (
          <div className="dropzone large" data-testid="dropzone">
            <IconImport size={20} />
            <p className="drop-title">Drop a Canvas .ics export</p>
            <p className="muted">In Canvas, open Calendar, then Calendar Feed, and download the .ics file. Folio reads it on this computer and shows every change before saving.</p>
            <div className="drop-actions">
              <button className="btn primary" onClick={pickFile} data-testid="choose-ics">
                Choose .ics
              </button>
            </div>
          </div>
        )}

        {file && (
          <div className="file-line">
            <span className="stamp">File</span>
            <span className="file-name ellipsis">{plan?.filename ?? displayFilename(file.name)}</span>
            <button
              className="btn ghost small push"
              onClick={() => {
                setFile(null);
                setPlan(null);
                setError(null);
              }}
            >
              Choose another
            </button>
          </div>
        )}

        {error && (
          <div className="callout error" role="alert">
            <p className="callout-title">This file can't be imported.</p>
            <p>{error}</p>
          </div>
        )}

        {plan && (
          <div className="confirm-inline">
            <span className="muted num">
              {plan.counts.add} new · {plan.counts.update} updated · {plan.counts.missing} not in file
            </span>
            <button className="btn primary small" disabled={busy || !!nothingToDo} onClick={confirm}>
              {nothingToDo ? "Already up to date" : `Import into ${plan.semester_name}`}
            </button>
          </div>
        )}
        {plan && <Preview plan={plan} />}
      </section>

      <aside className="rail import-rail" aria-label="Import summary">
        {plan ? (
          <div className="rail-stack sticky">
            <section className="rail-block" data-testid="import-summary">
              <p className="stamp">Review</p>
              <p className="rail-title">{plan.semester_name}</p>
              <dl className="tally num">
                <dt>New</dt>
                <dd>{plan.counts.add}</dd>
                <dt>Updated</dt>
                <dd>
                  {plan.counts.update}
                  {plan.counts.moved ? <span className="muted"> · {plan.counts.moved} moved</span> : null}
                </dd>
                <dt>Unchanged</dt>
                <dd>{plan.counts.unchanged}</dd>
                <dt>Not in this file</dt>
                <dd>{plan.counts.missing}</dd>
                <dt>Skipped</dt>
                <dd>{plan.counts.skipped}</dd>
                <dt>Warnings</dt>
                <dd className={plan.counts.warnings ? "warn-text" : ""}>{plan.counts.warnings}</dd>
              </dl>
              <p className="rail-line muted">Done marks, your course and type choices, and personal tasks are never changed by an import.</p>
            </section>
            <div className="confirm-bar">
              <button className="btn ghost" onClick={() => navigate("overview")}>
                Cancel
              </button>
              <button className="btn primary" disabled={busy || !!nothingToDo} onClick={confirm} data-testid="confirm-import">
                {nothingToDo ? "Already up to date" : `Import into ${plan.semester_name}`}
              </button>
            </div>
          </div>
        ) : (
          <div className="rail-stack">
            <section className="rail-block">
              <p className="stamp">What gets imported</p>
              <p className="rail-line muted">Canvas assignments become trackable items. Calendar events, like class meetings or exam sessions, show on the Calendar but aren't treated as assignments.</p>
              <p className="rail-line muted">Entries Folio can't represent faithfully are listed as skipped, with the reason.</p>
            </section>
          </div>
        )}
      </aside>
      </div>
    </div>
  );
}

function Preview({ plan }: { plan: ImportPlan }) {
  const c = plan.counts;
  const warnings = plan.warnings.filter((w) => w.severity === "warning");
  const notes = plan.warnings.filter((w) => w.severity === "info");
  return (
    <div className="preview" data-testid="import-preview">
      <p className="preview-sentence">
        {plan.total_entries === 0 ? (
          "This calendar has no entries."
        ) : (
          <>
            Found {plural(plan.total_entries, "entry", "entries")}
            {plan.calendar_name ? <span className="muted"> in “{plan.calendar_name}”</span> : null}.{" "}
            {c.add > 0 && (
              <>
                {plural(c.add_assignments, "new assignment")}
                {c.add_events ? ` and ${plural(c.add_events, "calendar event")}` : ""} will be added.{" "}
              </>
            )}
            {c.update > 0 && <>{plural(c.update, "item")} will be updated. </>}
            {c.add === 0 && c.update === 0 && "Nothing new to add. "}
          </>
        )}
      </p>

      {plan.in_other_semesters.length > 0 && (
        <div className="callout">
          <p className="callout-title">Check the term</p>
          {plan.in_other_semesters.map((o) => (
            <p key={o.semester_id}>
              {o.count} of these entries {o.count === 1 ? "already exists" : "already exist"} in {o.name}. Importing here makes separate copies.
            </p>
          ))}
        </div>
      )}
      {plan.outside_semester_dates > 0 && (
        <div className="callout">
          <p>{plural(plan.outside_semester_dates, "entry", "entries")} fall outside this term's dates.</p>
        </div>
      )}

      {plan.updates.length > 0 && (
        <PreviewSection title="Updated" count={plan.updates.length}>
          {plan.updates.map((u) => (
            <li key={u.item_id} className="pv-row">
              <span className="pv-kind">{u.moved_deadline ? "Moved" : u.reappeared ? "Back" : "Changed"}</span>
              <span className="pv-title ellipsis">{u.title}</span>
              <span className="pv-meta num">
                {u.changes
                  .filter((f) => f.field !== "notes")
                  .map((f) => (f.field === "due_date" ? `${f.before ? shortDate(f.before) : "—"} → ${f.after ? shortDate(f.after) : "—"}` : FIELD_LABEL[f.field] ?? f.field))
                  .join(" · ") || (u.changes.some((f) => f.field === "notes") ? "notes" : "back in export")}
              </span>
              <span className="pv-status">{u.status === "done" ? "stays done" : ""}</span>
            </li>
          ))}
        </PreviewSection>
      )}

      {plan.adds.length > 0 && (
        <PreviewSection title="New" count={plan.adds.length}>
          {plan.adds.map((a) => (
            <AddRow key={a.uid} a={a} />
          ))}
        </PreviewSection>
      )}

      {plan.missing.filter((m) => !m.already_flagged).length > 0 && (
        <PreviewSection title="Not in this export" count={plan.counts.missing} note="Kept and flagged, not deleted.">
          {plan.missing
            .filter((m) => !m.already_flagged)
            .map((m) => (
              <li key={m.item_id} className="pv-row">
                <span className="pv-kind">Kept</span>
                <span className="pv-title ellipsis">{m.title}</span>
                <span className="pv-meta num">{shortDate(m.due_date)}</span>
                <span className="pv-status">{m.status === "done" ? "done" : ""}</span>
              </li>
            ))}
        </PreviewSection>
      )}

      {warnings.length > 0 && <IssueSection title="Warnings" issues={warnings} />}
      {plan.skipped.length > 0 && <IssueSection title="Skipped" issues={plan.skipped} />}
      {notes.length > 0 && <IssueSection title="Notes" issues={notes} collapsed />}
    </div>
  );
}

function AddRow({ a }: { a: Candidate }) {
  return (
    <li className="pv-row">
      <span className={"pv-kind" + (a.kind === "event" ? " event" : "")}>{a.kind === "event" ? "Event" : a.type_unclear ? "Unclear" : TYPE_LABEL[a.item_type ?? "assignment"]}</span>
      <span className="pv-title ellipsis">{a.title}</span>
      <span className="pv-meta num">
        {shortDate(a.due_date)} · {a.all_day ? "all day" : time12(a.due_time)}
      </span>
      <span className="pv-status ellipsis">{a.course_label ?? <span className="warn-text">no course</span>}</span>
    </li>
  );
}

function PreviewSection({ title, count, note, children }: { title: string; count: number; note?: string; children: React.ReactNode }) {
  return (
    <section className="pv-section">
      <div className="block-head">
        <h2 className="group-h">
          {title} <span className="group-count num">{count}</span>
        </h2>
        {note && <span className="muted small-note">{note}</span>}
      </div>
      <ul className="pv-list inset-list">{children}</ul>
    </section>
  );
}

function IssueSection({ title, issues, collapsed }: { title: string; issues: Issue[]; collapsed?: boolean }) {
  const [open, setOpen] = useState(!collapsed);
  const grouped = useMemo(() => {
    const m = new Map<string, Issue[]>();
    for (const i of issues) m.set(i.code, [...(m.get(i.code) ?? []), i]);
    return [...m.entries()];
  }, [issues]);
  return (
    <section className="pv-section">
      <div className="block-head">
        <h2 className="group-h">
          {title} <span className="group-count num">{issues.length}</span>
        </h2>
        <button className="link-line small push" onClick={() => setOpen((o) => !o)} aria-expanded={open}>
          {open ? "Hide" : "Show"}
        </button>
      </div>
      {open && (
        <ul className="pv-list inset-list issues">
          {grouped.flatMap(([code, list]) =>
            list.slice(0, 12).map((i, idx) => (
              <li key={code + idx} className="pv-row issue">
                <span className="pv-kind num">{i.line ? `L${i.line}` : "—"}</span>
                <span className="pv-title">
                  {i.title && <span className="issue-title">“{i.title}” </span>}
                  <span className="muted">{i.message}</span>
                </span>
              </li>
            )),
          )}
        </ul>
      )}
    </section>
  );
}
