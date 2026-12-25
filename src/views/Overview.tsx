import { useCallback, useEffect, useState } from "react";
import { api, errorMessage, type Item, type Overview } from "../api";
import { Appbar } from "../components/Appbar";
import { ItemDetail } from "../components/ItemDetail";
import { IconCheck, IconImport, IconPlus, IconToday } from "../components/Icons";
import { addDays, courseLabel, instantLocal, plural, relativeDay, shortDate, stamp, time12 } from "../lib/format";
import { useApp } from "../state";

export function OverviewView() {
  const { semester, version, boot, openTaskEditor, toast, navigate } = useApp();
  const [data, setData] = useState<Overview | null>(null);
  const [selected, setSelected] = useState<Item | null>(null);

  useEffect(() => {
    let live = true;
    api
      .overview(semester)
      .then((o) => {
        if (!live) return;
        setData(o);
        const pool = [...o.overdue, ...o.upcoming_appointments, ...o.next_days.flatMap((g) => g.items), ...(o.next_deadline ? [o.next_deadline] : [])];
        setSelected((s) => (s ? pool.find((i) => i.id === s.id) ?? null : null));
      })
      .catch((e) => toast({ text: errorMessage(e), tone: "error" }));
    return () => {
      live = false;
    };
  }, [semester, version, toast]);

  const close = useCallback(() => {
    setSelected((s) => {
      if (s) requestAnimationFrame(() => rowEl(s.id)?.focus({ preventScroll: true }));
      return null;
    });
  }, []);

  const goToday = useCallback(() => {
    const smooth = !window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const target = document.getElementById("ov-today");
    const main = document.getElementById("main");
    if (target && main) {
      const top = target.getBoundingClientRect().top - main.getBoundingClientRect().top + main.scrollTop - 68;
      main.scrollTo({ top: Math.max(0, top), behavior: smooth ? "smooth" : "auto" });
      target.querySelector<HTMLElement>("li[data-item-id]")?.focus({ preventScroll: true });
    } else {
      main?.scrollTo({ top: 0, behavior: smooth ? "smooth" : "auto" });
    }
  }, []);

  // Esc closes the pane; T jumps to today. Ignored while typing or while a dialog is open.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey) return;
      if (document.querySelector('[role="dialog"]')) return;
      const t = e.target as HTMLElement | null;
      const typing = !!t && (t.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName));
      if (e.key === "Escape" && selected) {
        e.preventDefault();
        close();
      } else if (!typing && (e.key === "t" || e.key === "T")) {
        e.preventDefault();
        goToday();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [selected, close, goToday]);

  if (!data) return <div className="ov page" />;
  const name = boot.settings.display_name.trim();
  const today = data.next_days.find(g => g.date === data.today)?.items ?? [];
  const open = today.filter(i => i.status !== "done");
  const done = today.filter(i => i.status === "done");
  const later = data.next_days.flatMap(g => g.date === data.today ? [] : g.items)
    .filter(i => !i.appointment && i.status !== "done");
  const beyondWeek = data.next_deadline && data.next_deadline.due_date > addDays(data.today, 6) ? data.next_deadline : null;
  const paneOpen = !!selected;
  const select = (i: Item) => i.kind === "shopping" ? navigate("shopping", {selectId:i.id}) : setSelected(i);
  const row = (item: Item, withDate = true) => (
    <OvRow key={item.id} item={item} selected={selected?.id === item.id} paneOpen={paneOpen}
      withDate={withDate} onSelect={select} today={data.today} />
  );

  return (
    <div className={"ov page" + (paneOpen ? " has-pane" : "")}>
      <Appbar
        label="Overview"
        context={
          <p className="stamp num ov-dateline" data-testid="date-line">
            {stamp(data.today)} <span className="sep">—</span> {data.semester.name.toUpperCase()}
          </p>
        }
      >
        <button className="tb-btn" onClick={goToday} title="Jump to today (T)" data-testid="toolbar-today">
          <IconToday />
          <span>Today</span>
        </button>
        <button className="tb-btn icon" onClick={() => openTaskEditor(null)} title="Add a task or appointment (Ctrl+N)" aria-label="Add Task" data-testid="toolbar-add">
          <IconPlus />
        </button>
      </Appbar>

      <div className="page-body">
        <div className="content ov-content">
          <header className="page-head ov-head">
            <h1 className="page-title">{name ? `Your day, ${name}.` : "Your day."}</h1>
            {data.has_items && <Counts data={data} />}
          </header>

          {!data.has_items ? (
            <EmptyNoCalendar semesterName={data.semester.name} />
          ) : (
              <div className="ov-grid">
                <div className="ov-agenda">
                  <section className="ov-sec is-today" id="ov-today" aria-label="Today">
                    <h2 className="group-h">Today <span className="group-sub num">{shortDate(data.today)}</span>
                      {done.length > 0 && <span className="group-count">{done.length} done</span>}
                    </h2>
                    {today.length ? (
                      <AgendaList items={[...open, ...done]} limit={4} render={i => row(i, false)} />
                    ) : <p className="inset-list inset-empty muted">Nothing scheduled today.</p>}
                  </section>

                  {data.overdue.length > 0 && (
                    <section className="ov-sec is-overdue">
                      <h2 className="group-h">Overdue <span className="group-count num">{data.overdue.length}</span></h2>
                      <AgendaList items={data.overdue} limit={3} render={i => row(i)} />
                    </section>
                  )}

                  <section className="ov-sec">
                    <h2 className="group-h">Ahead <span className="group-sub">{shortDate(addDays(data.today, 1))} – {shortDate(addDays(data.today, 6))}</span>
                      <button className="link-line group-count" onClick={() => navigate("calendar")}>Calendar →</button>
                    </h2>
                    {later.length ? <AgendaList items={later} limit={4} render={i => row(i)} /> :
                      <p className="inset-list inset-empty muted">No tasks, classes or shopping planned for these days.</p>}
                  </section>
                </div>

                <section className="ov-sec ov-appts" aria-label="Upcoming appointments">
                  <h2 className="group-h">Upcoming appointments
                    <span className="group-count">All terms</span>
                  </h2>
                  {data.upcoming_appointments.length ? (
                    <ul className="inset-list ov-rows">{data.upcoming_appointments.map(i => row(i))}</ul>
                  ) : <p className="inset-list inset-empty muted">No appointments scheduled after today.</p>}
                </section>

                {beyondWeek && (
                  <section className="ov-sec">
                    <h2 className="group-h">Next deadline beyond this week
                      <button className="link-line group-count" onClick={() => navigate("assignments")}>Assignments →</button>
                    </h2>
                    <ul className="inset-list ov-rows">{row(beyondWeek)}</ul>
                  </section>
                )}
                <Footer data={data} />
              </div>
          )}
        </div>

        {selected && (
          <aside className="inspector ov-pane" aria-label="Details" data-testid="detail-pane">
            <ItemDetail item={selected} onClose={close} />
          </aside>
        )}
      </div>
    </div>
  );
}

function rowEl(id: string) {
  return document.querySelector<HTMLElement>(`.ov li[data-item-id="${CSS.escape(id)}"]`);
}

function AgendaList({ items, limit, render }: {
  items: Item[];
  limit: number;
  render: (item: Item) => JSX.Element;
}) {
  const [expanded, setExpanded] = useState(false);
  return (
    <>
      <ul className="inset-list ov-rows">{items.slice(0, expanded ? items.length : limit).map(render)}</ul>
      {items.length > limit && (
        <button className="link-line ov-more" aria-expanded={expanded} onClick={() => setExpanded(!expanded)}>
          {expanded ? "Show less" : `Show ${items.length - limit} more`}
        </button>
      )}
    </>
  );
}

function OvRow({
  item,
  selected,
  paneOpen,
  onSelect,
  withDate,
  today,
}: {
  today: string;
  item: Item;
  selected: boolean;
  paneOpen: boolean;
  onSelect: (i: Item) => void;
  withDate?: boolean;
}) {
  const { toggleItem } = useApp();
  const done = item.status === "done";
  const event = (item.kind === "event" && !item.appointment) || item.kind === "shopping";
  const date = shortDate(item.due_date) + (item.due_date.slice(0, 4) !== today.slice(0, 4) ? " " + item.due_date.slice(0, 4) : "");
  const when = item.all_day ? "All day" : time12(item.due_time);
  const cls = ["ov-row", done ? "is-done" : "", item.overdue ? "is-overdue" : "", selected ? "is-selected" : ""].join(" ");
  return (
    <li
      className={cls}
      tabIndex={0}
      data-item-id={item.id}
      title={item.title}
      aria-selected={selected}
      onClick={() => onSelect(item)}
      onFocus={(e) => {
        // With the pane open, moving through the list keeps the pane in step.
        if (paneOpen && !selected && e.target === e.currentTarget) onSelect(item);
      }}
      onKeyDown={(e) => {
        if (e.target !== e.currentTarget) return;
        if (e.key === "Enter") onSelect(item);
        else if ((e.key === "x" || e.key === " ") && !event) {
          e.preventDefault();
          toggleItem(item);
        } else if (e.key === "ArrowDown" || e.key === "j") {
          e.preventDefault();
          moveFocus(e.currentTarget, 1);
        } else if (e.key === "ArrowUp" || e.key === "k") {
          e.preventDefault();
          moveFocus(e.currentTarget, -1);
        }
      }}
    >
      {event ? (
        <span className="ov-event-mark" aria-hidden="true" />
      ) : (
        <button
          className={"check ov-check" + (done ? " checked" : "")}
          role="checkbox"
          aria-checked={done}
          aria-label={done ? `Reopen ${item.title}` : `Mark ${item.title} done`}
          title={done ? "Reopen (local status)" : "Mark done (local status — not a Canvas submission)"}
          onClick={(e) => {
            e.stopPropagation();
            toggleItem(item);
          }}
        >
          {done && <IconCheck size={11} />}
        </button>
      )}
      <div className="ov-body">
        <span className="title-text ov-title">{item.title}</span>
        <span className="ov-meta num">
          <span className={"ov-course" + (item.course ? " has-dot" : "")}>
            {item.course ? (
              <>
                <span className={`dot dot-${item.course.color}`} aria-hidden="true" />
                <span className="course-code" title={item.course.name}>
                  {courseLabel(item.course)}
                </span>
              </>
            ) : item.kind === "shopping" ? ("Shopping") : item.appointment ? (item.appointment.state === "attending" ? "Currently attending" : withDate ? item.location || relativeDay(item.due_date, today) : "Personal appointment") : item.source === "local" ? (
              "Personal"
            ) : (
              "No course"
            )}
          </span>
          {event && item.source === "ics" && <span>Calendar event</span>}
          {item.not_in_latest_import && (
            <span className="ov-flag" title="This item wasn't in the most recent import. It was kept, not deleted.">
              Not in latest import
            </span>
          )}
          {item.overdue && <span className="visually-hidden">Overdue</span>}
          {done && <span className="visually-hidden">Done</span>}
        </span>
      </div>
      <span className="ov-when num">
        {withDate ? <>{date}<span className="ov-when-sub">{when}</span></> : when}
      </span>
    </li>
  );
}

function moveFocus(el: HTMLElement, dir: 1 | -1) {
  const rows = Array.from(document.querySelectorAll<HTMLElement>(".ov li[data-item-id]"));
  const next = rows[rows.indexOf(el) + dir];
  if (next) {
    next.focus();
    next.scrollIntoView({ block: "nearest" });
  }
}

function Counts({ data }: { data: Overview }) {
  return (
    <p className="page-sub ov-summary num">
      {data.overdue.length > 0 && <><span className="overdue">{data.overdue.length} overdue</span><span className="ov-dot">·</span></>}
      {data.due_next_7_open > 0 ? `${plural(data.due_next_7_open, "task")} due over the next 7 days`
        : data.upcoming_appointments.length ? `Next appointment after today · ${shortDate(data.upcoming_appointments[0].due_date)} at ${time12(data.upcoming_appointments[0].due_time)}`
        : "No tasks due in the next 7 days"}
    </p>
  );
}

function Footer({ data }: { data: Overview }) {
  const { navigate } = useApp();
  return (
    <footer className="ov-foot">
      {data.unclear_count > 0 && (
        <button className="link-line" onClick={() => navigate("courses")}>
          {plural(data.unclear_count, "imported item")} with an unclear type or course →
        </button>
      )}
      {data.not_in_latest_import > 0 && (
        <button className="link-line" onClick={() => navigate("assignments")}>
          {plural(data.not_in_latest_import, "item")} missing from the latest export (kept) →
        </button>
      )}
      {data.last_import ? (
        <p className="ov-foot-line num">
          Imported {instantLocal(data.last_import.at)} · {data.last_import.filename} ·{" "}
          <button className="link-line inline" onClick={() => navigate("import")}>
            Reimport a newer export
          </button>
        </p>
      ) : (
        <p className="ov-foot-line">No calendar imported for {data.semester.name}. <button className="link-line inline" onClick={() => navigate("import")}>Import .ics →</button></p>
      )}
    </footer>
  );
}

function EmptyNoCalendar({ semesterName }: { semesterName: string }) {
  const { pickFile, openTaskEditor } = useApp();
  return (
    <div className="dropzone large" data-testid="empty-no-calendar">
      <IconImport size={22} />
      <p className="drop-title">No calendar imported for {semesterName}.</p>
      <p className="muted">Export your calendar from Canvas as an .ics file, then drop it anywhere in this window. You'll review every change before anything is saved.</p>
      <div className="drop-actions">
        <button className="btn primary" onClick={pickFile} data-testid="choose-ics">
          Choose .ics
        </button>
        <button className="btn" onClick={() => openTaskEditor(null)}>
          Add a personal task
        </button>
      </div>
    </div>
  );
}
