import { useCallback, useEffect, useState } from "react";
import { api, errorMessage, type Item, type Overview } from "../api";
import { Appbar } from "../components/Appbar";
import { ItemDetail } from "../components/ItemDetail";
import { IconCheck, IconImport, IconPlus, IconToday } from "../components/Icons";
import { courseLabel, instantLocal, monthShort, parseYmd, plural, relativeDay, shortDate, stamp, time12, untilInstant } from "../lib/format";
import { useApp } from "../state";

/*
 * Overview, laid out like a Reminders smart list. The unified toolbar holds Today and Add;
 * the page opens with the greeting title, a one-line count, and the single next deadline.
 * Today is the first inset list. Overdue sits beside it on wide windows (below it otherwise),
 * still visible but second. The rest of the week follows, then the import status line.
 * A detail inspector exists only while something is selected.
 */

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
        const pool = [...o.overdue, ...o.next_days.flatMap((g) => g.items), ...(o.next_deadline ? [o.next_deadline] : [])];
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
    const target = document.getElementById("ov-today") ?? document.getElementById("ov-next");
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
  const upcoming = data.next_days.reduce((n, g) => n + g.items.length, 0);
  const todayGroup = data.next_days.find((g) => g.date === data.today);
  const later = data.next_days.filter((g) => g.date !== data.today);
  const paneOpen = !!selected;
  const select = (i: Item) => i.kind === "shopping" ? navigate("shopping", {selectId:i.id}) : setSelected(i);
  const selectNext = () => {
    const next = data.next_deadline;
    if (!next) return;
    const inList = rowEl(next.id);
    setSelected(next);
    inList?.scrollIntoView({ block: "nearest" });
  };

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
            <>
              <div className={"ov-grid" + (data.overdue.length > 0 ? " has-side" : "")}>
                {data.next_deadline && <UpNext item={data.next_deadline} data={data} selected={selected?.id === data.next_deadline.id} onSelect={selectNext} />}

                <section className="ov-sec ov-today-sec is-today" id="ov-today" aria-label={`Today, ${data.today}`}>
                  <h2 className="group-h">
                    Today <span className="group-sub num">{shortDate(data.today)}</span>
                    {todayGroup && <span className="group-count num">{todayGroup.items.length}</span>}
                  </h2>
                  {todayGroup ? (
                    <ul className="inset-list ov-rows">
                      {todayGroup.items.map((i) => (
                        <OvRow key={i.id} item={i} selected={selected?.id === i.id} paneOpen={paneOpen} onSelect={select} />
                      ))}
                    </ul>
                  ) : upcoming === 0 ? (
                    <div className="inset-list inset-empty" data-testid="empty-week">
                      <p className="quiet-title">Nothing scheduled in the next 7 days.</p>
                      <p className="muted">
                        {data.next_deadline
                          ? `The next deadline is ${data.next_deadline.title}, ${shortDate(data.next_deadline.due_date)}.`
                          : data.open_count === 0
                            ? "Every tracked item in this term is done."
                            : "No upcoming deadlines are scheduled."}
                      </p>
                    </div>
                  ) : (
                    <div className="inset-list inset-empty">
                      <p className="muted">Nothing scheduled today.</p>
                    </div>
                  )}
                </section>

                {data.overdue.length > 0 && (
                  <section className="ov-sec ov-side is-overdue" aria-labelledby="ov-overdue-h">
                    <h2 id="ov-overdue-h" className="group-h">
                      Overdue <span className="group-count num">{data.overdue.length}</span>
                    </h2>
                    <ul className="inset-list ov-rows">
                      {data.overdue.map((i) => (
                        <OvRow key={i.id} item={i} withDate selected={selected?.id === i.id} paneOpen={paneOpen} onSelect={select} />
                      ))}
                    </ul>
                  </section>
                )}

                <div id="ov-next" className="ov-later">
                  {later.length > 0 && (
                    <h2 className="group-h ov-later-h">
                      Next 7 Days <span className="group-count num">{later.reduce((n, g) => n + g.items.length, 0)}</span>
                    </h2>
                  )}
                  {later.map((g) => (
                    <section key={g.date} className="ov-day" aria-label={`${relativeDay(g.date, data.today)}, ${g.date}`}>
                      <h3 className="day-h">
                        {relativeDay(g.date, data.today)} <span className="group-sub num">{relativeDay(g.date, data.today) === "Tomorrow" ? shortDate(g.date) : dayMonth(g.date)}</span>
                      </h3>
                      <ul className="inset-list ov-rows">
                        {g.items.map((i) => (
                          <OvRow key={i.id} item={i} selected={selected?.id === i.id} paneOpen={paneOpen} onSelect={select} />
                        ))}
                      </ul>
                    </section>
                  ))}
                </div>

                <Footer data={data} />
              </div>
            </>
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

function dayMonth(d: string) {
  return `${parseYmd(d).d} ${monthShort(d)}`;
}

function OvRow({
  item,
  selected,
  paneOpen,
  onSelect,
  withDate,
}: {
  item: Item;
  selected: boolean;
  paneOpen: boolean;
  onSelect: (i: Item) => void;
  withDate?: boolean;
}) {
  const { toggleItem } = useApp();
  const done = item.status === "done";
  const event = (item.kind === "event" && !item.appointment) || item.kind === "shopping";
  const when = item.all_day ? "All day" : time12(item.due_time);
  const cls = ["ov-row", done ? "is-done" : "", item.overdue ? "is-overdue" : "", selected ? "is-selected" : ""].join(" ");
  return (
    <li
      className={cls}
      tabIndex={0}
      data-item-id={item.id}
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
            ) : item.kind === "shopping" ? ("Shopping") : item.appointment ? (item.appointment.state === "attending" ? "Currently attending" : "Personal appointment") : item.source === "local" ? (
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
      <span className="ov-when num">{withDate ? <>{shortDate(item.due_date)}<span className="ov-when-sub">{item.all_day ? "all day" : time12(item.due_time)}</span></> : when}</span>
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
      {data.overdue.length > 0 ? <span className="overdue">{data.overdue.length} overdue</span> : <span>Nothing overdue</span>}
      <span className="ov-dot" aria-hidden="true">·</span>
      <span>{data.due_next_7_open} open in the next 7 days</span>
    </p>
  );
}

/** The single next deadline: the first thing to act on. Selecting it opens its detail. */
function UpNext({ item, data, selected, onSelect }: { item: Item; data: Overview; selected: boolean; onSelect: () => void }) {
  return (
    <button className={"upnext" + (selected ? " is-selected" : "")} onClick={onSelect} data-testid="next-deadline" title="Show details">
      <span className="upnext-label">Next up</span>
      <span className="upnext-title">{item.title}</span>
      <span className="upnext-when num">
        {relativeDay(item.due_date, data.today)}
        {item.all_day ? "" : ` at ${time12(item.due_time)}`}
        {!item.all_day && <span className="upnext-soft"> · {untilInstant(item.due_at, data.now)}</span>}
      </span>
      {item.course && (
        <span className="upnext-course">
          <span className={`dot dot-${item.course.color}`} aria-hidden="true" />
          {courseLabel(item.course)}
        </span>
      )}
    </button>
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
        <p className="ov-foot-line">No calendar imported for {data.semester.name}.</p>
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
