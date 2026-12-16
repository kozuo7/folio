import { useEffect, useState } from "react";
import { api, errorMessage, ITEM_TYPES, type Course, type Item } from "../api";
import { PLANNER_TZ, longDate, relativeDay, time12, TYPE_LABEL, untilInstant } from "../lib/format";
import { useApp } from "../state";
import { CourseTag, statusText } from "./Agenda";
import { IconClose } from "./Icons";

const recordedTime = (at: string) => new Date(at).toLocaleString("en-US", {
  timeZone: PLANNER_TZ, month: "short", day: "numeric", hour: "numeric", minute: "2-digit",
});

function timing(seconds: number | null) {
  if (seconds === null) return "";
  if (seconds === 0) return " · on time";
  const minutes = Math.floor(Math.abs(seconds) / 60);
  return ` · ${minutes || "<1"} min ${seconds < 0 ? "early" : "late"}`;
}

export function ItemDetail({ item, onClose }: { item: Item; onClose: () => void }) {
  const { boot, toggleItem, openTaskEditor, refresh, toast } = useApp();
  const [courses, setCourses] = useState<Course[]>([]);
  useEffect(() => {
    api.courses(item.semester_id).then(setCourses).catch(() => {});
  }, [item.semester_id]);

  // Esc closes the inspector on every page (Overview also restores row focus via its own onClose).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      if (document.querySelector('[role="dialog"]')) return;
      const t = e.target as HTMLElement | null;
      if (t && (t.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName))) return;
      onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const patch = async (p: Parameters<typeof api.updateItem>[1]) => {
    try {
      await api.updateItem(item.id, p);
      refresh();
    } catch (e) {
      toast({ text: errorMessage(e), tone: "error" });
    }
  };

  const appointment = item.appointment;
  async function checkIn() {
    try {
      const { change_id } = await api.checkIn(item.id);
      refresh();
      if (change_id) toast({ text: "Checked in", undo: async () => { await api.undo(change_id); refresh(); } });
    } catch (e) {
      toast({ text: errorMessage(e), tone: "error" });
    }
  }
  const done = item.status === "done";
  return (
    <div className="detail" aria-label="Item details">
      <div className="detail-head">
        <p className="stamp">{item.kind === "task" ? "Personal task" : item.kind === "event" ? (appointment ? "Personal appointment" : "Calendar event") : TYPE_LABEL[item.type ?? ""] ?? "Assignment"}</p>
        <button className="icon-btn" onClick={onClose} aria-label="Close details" title="Close (Esc)">
          <IconClose size={14} />
        </button>
      </div>
      <h2 className="detail-title">{item.title}</h2>
      <dl className="facts">
        <dt>{item.kind === "event" ? "When" : "Due"}</dt>
        <dd className="num">
          {longDate(item.due_date)} · {item.all_day ? "all day" : time12(item.due_time)}
          <span className="muted"> — {relativeDay(item.due_date, boot.today)}{item.kind !== "event" && !item.all_day && item.status === "open" ? `, ${untilInstant(item.due_at, boot.now)}` : ""}</span>
        </dd>
        <dt>{appointment ? "Calendar" : "Course"}</dt>
        <dd>
          <CourseTag item={item} />
        </dd>
        {(appointment || item.kind !== "event") && (
          <>
            <dt>Status</dt>
            <dd className={item.overdue ? "overdue" : ""}>{statusText(item)}</dd>
          </>
        )}
        {appointment?.arrived_at && <>
          <dt>Arrived</dt><dd>{recordedTime(appointment.arrived_at)}{timing(appointment.offset_seconds)}</dd>
        </>}
        {appointment && item.completed_at && <>
          <dt>Finished</dt><dd>{recordedTime(item.completed_at)}</dd>
        </>}
        {item.location && (
          <>
            <dt>Where</dt>
            <dd>{item.location}</dd>
          </>
        )}
        <dt>Source</dt>
        <dd className="muted">
          {item.source === "ics" ? "Canvas .ics import" : "Added in Folio"}
          {item.not_in_latest_import && " · not in the latest import (kept)"}
        </dd>
        <dt>ID</dt>
        <dd className="num muted">{item.id}</dd>
      </dl>

      {(appointment || item.kind !== "event") && (
        <div className="detail-actions">
          <button className={"btn" + (done ? "" : " primary")} onClick={() => toggleItem(item)} data-testid="detail-toggle">
            {done ? "Reopen" : "Mark done"}
          </button>
          {appointment?.state === "scheduled" && <button className="btn" onClick={checkIn}>Check in</button>}
          {appointment && <button className="btn ghost" data-testid="edit-appointment" onClick={() => openTaskEditor(item)}>Edit</button>}
          {item.kind === "task" && (
            <>
              <button className="btn ghost" onClick={() => openTaskEditor(item)}>
                Edit
              </button>
              <button
                className="btn ghost danger"
                onClick={async () => {
                  try {
                    const r = await api.deleteTask(item.id);
                    const cid = r.change_id;
                    onClose();
                    refresh();
                    toast({
                      text: `Deleted “${item.title}”`,
                      undo: cid
                        ? async () => {
                            await api.undo(cid);
                            refresh();
                          }
                        : undefined,
                    });
                  } catch (e) {
                    toast({ text: errorMessage(e), tone: "error" });
                  }
                }}
              >
                Delete
              </button>
            </>
          )}
        </div>
      )}
      {item.kind !== "event" && <p className="fineprint">Done is a local tracking status in Folio. It doesn't submit anything to Canvas.</p>}

      {item.kind === "assignment" && (
        <div className="detail-edit">
          <label className="field">
            <span>Course</span>
            <select value={item.course?.id ?? ""} onChange={(e) => patch({ course_id: e.target.value })}>
              <option value="">No course</option>
              {courses.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.code ? `${c.code} — ${c.name}` : c.name}
                </option>
              ))}
            </select>
          </label>
          <label className="field">
            <span>Type{item.type_unclear ? " — unclear from the title" : ""}</span>
            <select value={item.type ?? ""} onChange={(e) => patch({ item_type: e.target.value })}>
              <option value="">Unclear</option>
              {ITEM_TYPES.map((t) => (
                <option key={t} value={t}>
                  {TYPE_LABEL[t]}
                </option>
              ))}
            </select>
          </label>
        </div>
      )}

      {item.notes && (
        <section className="notes">
          <p className="stamp">Notes</p>
          <p className="notes-body">{item.notes}</p>
        </section>
      )}
    </div>
  );
}
