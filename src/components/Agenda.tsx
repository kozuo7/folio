import type { DayGroup, Item } from "../api";
import { courseLabel, dayNum, monthShort, parseYmd, relativeDay, time12, weekday } from "../lib/format";
import { useApp } from "../state";
import { IconCheck } from "./Icons";

export function statusText(i: Item): string {
  if (i.status === "done") return "Done";
  if (i.appointment) return i.appointment.state === "attending" ? "Currently attending" : "Scheduled";
  if (i.overdue) return "Overdue";
  return "Open";
}

export function CourseTag({ item }: { item: Item }) {
  if (!item.course) return <span className="course muted">{item.source === "local" ? "Personal" : "No course"}</span>;
  return (
    <span className="course" title={item.course.name}>
      <span className={`dot dot-${item.course.color}`} aria-hidden="true" />
      <span className="course-code">{courseLabel(item.course)}</span>
    </span>
  );
}

export function ItemRow({
  item,
  selected,
  onSelect,
  showDate,
}: {
  item: Item;
  selected?: boolean;
  onSelect?: (i: Item) => void;
  showDate?: boolean;
}) {
  const { toggleItem } = useApp();
  const done = item.status === "done";
  const cls = ["row", done ? "is-done" : "", item.overdue ? "is-overdue" : "", selected ? "is-selected" : ""].join(" ");
  return (
    <li
      className={cls}
      tabIndex={0}
      data-item-id={item.id}
      aria-selected={selected || undefined}
      onClick={() => onSelect?.(item)}
      onKeyDown={(e) => {
        if (e.target !== e.currentTarget) return;
        if (e.key === "Enter") onSelect?.(item);
        if (e.key === "x" || e.key === " ") {
          e.preventDefault();
          toggleItem(item);
        }
        if (e.key === "ArrowDown" || e.key === "j") {
          e.preventDefault();
          focusSibling(e.currentTarget, 1);
        }
        if (e.key === "ArrowUp" || e.key === "k") {
          e.preventDefault();
          focusSibling(e.currentTarget, -1);
        }
      }}
    >
      <button
        className={"check" + (done ? " checked" : "")}
        role="checkbox"
        aria-checked={done}
        aria-label={done ? `Reopen ${item.title}` : `Mark ${item.title} done`}
        title={done ? "Reopen (local status)" : "Mark done (local status — not a Canvas submission)"}
        onClick={(e) => {
          e.stopPropagation();
          toggleItem(item);
        }}
      >
        {done && <IconCheck size={12} />}
      </button>
      <span className="title">
        <span className="title-text">{item.title}</span>
        {item.kind === "task" && <span className="tag">Task</span>}
        {item.not_in_latest_import && (
          <span className="tag warn" title="This item wasn't in the most recent import. It was kept, not deleted.">
            Not in latest import
          </span>
        )}
      </span>
      <CourseTag item={item} />
      <span className="time num">
        {showDate ? (
          <>
            <span className="time-date">{weekday(item.due_date)} {dayNum(item.due_date)}</span>
            <span className="time-sub">{item.all_day ? "All day" : time12(item.due_time)}</span>
          </>
        ) : (
          time12(item.due_time)
        )}
      </span>
      {/* "Open" is the default state: read to screen readers, left out of the visual column. */}
      <span className={"status" + (item.overdue ? " overdue" : done ? " done" : "")}>
        {item.overdue || done ? statusText(item) : <span className="visually-hidden">{statusText(item)}</span>}
      </span>
    </li>
  );
}

function focusSibling(el: HTMLElement, dir: 1 | -1) {
  const rows = Array.from(document.querySelectorAll<HTMLElement>("li.row"));
  const i = rows.indexOf(el);
  rows[i + dir]?.focus();
}

/** Day-grouped inset lists: a day heading above each rounded group of rows. */
export function Agenda({
  groups,
  today,
  selectedId,
  onSelect,
}: {
  groups: DayGroup[];
  today: string;
  selectedId?: string | null;
  onSelect?: (i: Item) => void;
}) {
  return (
    <div className="agenda">
      {groups.map((g) => (
        <section key={g.date} className={"day" + (g.date === today ? " is-today" : "") + (g.date < today ? " is-past" : "")} aria-label={`${relativeDay(g.date, today)}, ${g.date}`}>
          <header className="day-h num">
            <span className="day-date">
              {weekday(g.date)} {parseYmd(g.date).d} {monthShort(g.date)}
            </span>
            <span className="day-rel">{relativeDay(g.date, today)}</span>
          </header>
          <ul className="rows inset-list">
            {g.items.map((i) => (
              <ItemRow key={i.id} item={i} selected={selectedId === i.id} onSelect={onSelect} />
            ))}
          </ul>
        </section>
      ))}
    </div>
  );
}
