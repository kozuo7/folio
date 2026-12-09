// Dates arrive from the core as local (America/Chicago) calendar strings — YYYY-MM-DD and HH:MM —
// so the UI never re-derives a day from a timestamp and can't drift across midnight.

const WD = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const WD_LONG = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MON = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

export type Ymd = { y: number; m: number; d: number };

export function parseYmd(s: string): Ymd {
  const [y, m, d] = s.split("-").map(Number);
  return { y, m, d };
}

function utc(s: string): Date {
  const { y, m, d } = parseYmd(s);
  return new Date(Date.UTC(y, m - 1, d));
}

export function ymd(dt: Date): string {
  return dt.toISOString().slice(0, 10);
}

export function addDays(s: string, n: number): string {
  const dt = utc(s);
  dt.setUTCDate(dt.getUTCDate() + n);
  return ymd(dt);
}

export function daysBetween(a: string, b: string): number {
  return Math.round((utc(b).getTime() - utc(a).getTime()) / 86_400_000);
}

export function weekday(s: string): string {
  return WD[utc(s).getUTCDay()];
}

export function weekdayLong(s: string): string {
  return WD_LONG[utc(s).getUTCDay()];
}

export function dayNum(s: string): string {
  return String(parseYmd(s).d).padStart(2, "0");
}

export function monthShort(s: string): string {
  return MON[parseYmd(s).m - 1];
}

/** "Wed 9 Dec" */
export function shortDate(s: string): string {
  const { d } = parseYmd(s);
  return `${weekday(s)} ${d} ${monthShort(s)}`;
}

/** "9 Dec 2026" */
export function longDate(s: string): string {
  const { y, d } = parseYmd(s);
  return `${d} ${monthShort(s)} ${y}`;
}

/** "TUE · 08 DEC 2026" */
export function stamp(s: string): string {
  const { y } = parseYmd(s);
  return `${weekday(s)} · ${dayNum(s)} ${monthShort(s)} ${y}`.toUpperCase();
}

/** "11:59 PM" from "23:59" */
export function time12(t: string | null): string {
  if (!t) return "All day";
  const [h, m] = t.split(":").map(Number);
  const ap = h >= 12 ? "PM" : "AM";
  const hh = h % 12 === 0 ? 12 : h % 12;
  return `${hh}:${String(m).padStart(2, "0")} ${ap}`;
}

export function relativeDay(date: string, today: string): string {
  const n = daysBetween(today, date);
  if (n === 0) return "Today";
  if (n === 1) return "Tomorrow";
  if (n === -1) return "Yesterday";
  if (n > 1 && n < 7) return weekdayLong(date);
  if (n < 0) return `${-n} days ago`;
  return `in ${n} days`;
}

/** Relative distance from now to an instant: "in 14 h", "in 3 days", "2 days ago". */
export function untilInstant(iso: string, nowIso: string): string {
  const ms = new Date(iso).getTime() - new Date(nowIso).getTime();
  const abs = Math.abs(ms);
  const h = abs / 3_600_000;
  let s: string;
  if (h < 1) s = `${Math.max(1, Math.round(abs / 60_000))} min`;
  else if (h < 36) s = `${Math.round(h)} h`;
  else s = `${Math.round(h / 24)} days`;
  return ms >= 0 ? `in ${s}` : `${s} ago`;
}

export const PLANNER_TZ = "America/Chicago";

/** Wall-clock rendering of a UTC instant in the planner's zone (for log timestamps). */
export function instantLocal(iso: string): string {
  const dt = new Date(iso);
  return dt.toLocaleString("en-US", { month: "short", day: "numeric", hour: "numeric", minute: "2-digit", timeZone: PLANNER_TZ });
}

/** Mirror of the core's filename sanitizer: never show a Canvas feed token. */
export function displayFilename(name: string): string {
  const base = name.split(/[\\/]/).pop() ?? name;
  return /^user_[A-Za-z0-9]{16,}(\.ics)?$/i.test(base) ? "canvas-export.ics" : base;
}

export function plural(n: number, one: string, many = one + "s"): string {
  return `${n} ${n === 1 ? one : many}`;
}

export function courseLabel(c: { code: string | null; name: string } | null): string {
  if (!c) return "No course";
  return c.code || c.name;
}

export const TYPE_LABEL: Record<string, string> = {
  assignment: "Assignment",
  homework: "Homework",
  quiz: "Quiz",
  exam: "Exam",
  discussion: "Discussion",
  lab: "Lab",
  project: "Project",
  reading: "Reading",
  paper: "Paper",
  event: "Event",
  task: "Task",
};
