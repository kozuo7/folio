import { useEffect, useState } from "react";
import { api, errorMessage, type Item, type Week } from "../api";
import { Appbar } from "../components/Appbar";
import { ItemDetail } from "../components/ItemDetail";
import { IconCheck, IconChevronLeft, IconChevronRight } from "../components/Icons";
import { addDays, courseLabel, longDate, monthShort, parseYmd, plural, PLANNER_TZ, time12, weekday } from "../lib/format";
import { useApp } from "../state";

function endTime(i: Item): string | null {
  if (!i.ends_at) return null;
  const d = new Date(i.ends_at);
  // Event end times are shown in the planner zone, same as start times.
  const t = d.toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit", timeZone: PLANNER_TZ });
  return t;
}

export function CalendarView() {
  const { semester, semesterName, version, boot, toast, toggleItem } = useApp();
  const [anchor, setAnchor] = useState<string>(boot.today);
  const [week, setWeek] = useState<Week | null>(null);
  const [selected, setSelected] = useState<Item | null>(null);

  useEffect(() => {
    let live = true;
    api
      .week(semester, anchor)
      .then((w) => {
        if (!live) return;
        setWeek(w);
        setSelected((s) => (s ? w.days.flatMap((d) => d.items).find((i) => i.id === s.id) ?? null : null));
      })
      .catch((e) => toast({ text: errorMessage(e), tone: "error" }));
    return () => {
      live = false;
    };
  }, [semester, version, anchor, toast]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement).tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || e.ctrlKey || e.metaKey) return;
      if (e.key === "[" || e.key === "ArrowLeft") setAnchor((a) => addDays(a, -7));
      if (e.key === "]" || e.key === "ArrowRight") setAnchor((a) => addDays(a, 7));
      if (e.key === "t") setAnchor(boot.today);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [boot.today]);

  if (!week) return <div className="page" />;
  const all = week.days.flatMap((d) => d.items);
  const work = all.filter((i) => i.kind !== "event");
  const events = all.filter((i) => i.kind === "event");
  const s = parseYmd(week.start);
  const e = parseYmd(week.end);
  const range = s.m === e.m ? `${monthShort(week.start)} ${s.d} – ${e.d}, ${e.y}` : `${monthShort(week.start)} ${s.d} – ${monthShort(week.end)} ${e.d}, ${e.y}`;

  return (
    <div className={"page calendar-view" + (selected ? " has-pane" : "")}>
      <Appbar label="Week" context={<p className="stamp">{semesterName}</p>}>
        <div className="tb-group">
          <button className="tb-btn icon" onClick={() => setAnchor((a) => addDays(a, -7))} aria-label="Previous week" title="Previous week ([)">
            <IconChevronLeft />
          </button>
          <button className="tb-btn" onClick={() => setAnchor(boot.today)} title="This week (T)">
            Today
          </button>
          <button className="tb-btn icon" onClick={() => setAnchor((a) => addDays(a, 7))} aria-label="Next week" title="Next week (])">
            <IconChevronRight />
          </button>
        </div>
      </Appbar>

      <div className="page-body">
      <section className="content cal-content">
        <header className="page-head cal-head">
          <h1 className="page-title num">{range}</h1>
          <section className="cal-summary" aria-label="Week summary">
            <p className="page-sub num">
              {plural(work.filter((i) => i.status === "open").length, "open item")}
              {work.some((i) => i.status === "done") ? `, ${work.filter((i) => i.status === "done").length} done` : ""}
              {events.length ? ` · ${plural(events.length, "calendar event")}` : ""}
              {all.length === 0 && " · Nothing scheduled this week."}
            </p>
            <p className="legend" aria-label="Legend">
              <span className="legend-key">
                <span className="legend-swatch work" /> Due — assignment or task
              </span>
              <span className="legend-key">
                <span className="legend-swatch event" /> Calendar event (not an assignment)
              </span>
              <span className="legend-key muted">
                <kbd>[</kbd> <kbd>]</kbd> change week · <kbd>T</kbd> today
              </span>
            </p>
          </section>
        </header>

        <div className="week" role="grid" aria-label={`Week of ${longDate(week.start)}`}>
          {week.days.map((d) => {
            const allDay = d.items.filter((i) => i.all_day);
            const timed = d.items.filter((i) => !i.all_day);
            return (
              <div key={d.date} role="gridcell" className={"week-col" + (d.date === week.today ? " is-today" : "") + (d.date < week.today ? " is-past" : "") + (d.items.length === 0 ? " is-empty" : "")}>
                <div className="week-day num">
                  <span className="week-wd">{weekday(d.date)}</span>
                  <span className="week-dn">{parseYmd(d.date).d}</span>
                </div>
                <div className="week-items">
                  {[...allDay, ...timed].map((i) => (
                    <div key={i.id} className="cal-entry" data-item-id={i.id}>
                      <button
                        className={["cal-item", `kind-${i.kind}`, i.course ? `c-${i.course.color}` : "c-none", i.status === "done" ? "is-done" : "", i.overdue ? "is-overdue" : "", selected?.id === i.id ? "is-selected" : ""].join(" ")}
                        onClick={() => setSelected(i)}
                        onKeyDown={(ev) => {
                          if (ev.key === "x" && (i.kind !== "event" || i.appointment)) {
                            ev.preventDefault();
                            toggleItem(i);
                          }
                        }}
                        title={i.title}
                      >
                        <span className="cal-time num">
                          {i.all_day ? (i.kind === "event" ? "All day" : "Due") : time12(i.due_time)}
                          {i.kind === "event" && endTime(i) ? `–${endTime(i)}` : ""}
                        </span>
                        <span className="cal-title">{i.title}</span>
                        {i.appointment && <span className="cal-appointment">{i.appointment.state === "attending" ? "Currently attending" : "Personal"}</span>}
                        {i.course && (
                          <span className="cal-course">
                            <span className={`dot dot-${i.course.color}`} aria-hidden="true" />
                            {courseLabel(i.course)}
                          </span>
                        )}
                      </button>
                      {i.appointment && (
                        <button className={"check cal-check" + (i.status === "done" ? " checked" : "")}
                          role="checkbox" aria-checked={i.status === "done"}
                          aria-label={i.status === "done" ? `Reopen ${i.title}` : `Mark ${i.title} done`}
                          onClick={() => toggleItem(i)}>
                          {i.status === "done" && <IconCheck size={11} />}
                        </button>
                      )}
                    </div>
                  ))}
                </div>
              </div>
            );
          })}
        </div>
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
