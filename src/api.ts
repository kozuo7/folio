import { invoke } from "@tauri-apps/api/core";

export type CourseRef = { id: string; name: string; code: string | null; color: string };

export type Item = {
  id: string;
  semester_id: string;
  kind: "assignment" | "task" | "event" | "shopping";
  source: "ics" | "local";
  type: string | null;
  type_unclear: boolean;
  title: string;
  course: CourseRef | null;
  course_label: string | null;
  course_override: boolean;
  all_day: boolean;
  due_date: string;
  due_time: string | null;
  due_at: string;
  ends_at: string | null;
  location: string | null;
  notes: string | null;
  status: "open" | "done";
  completed_at: string | null;
  appointment?: { state: "scheduled" | "attending" | "done"; arrived_at: string | null; offset_seconds: number | null };
  overdue: boolean;
  not_in_latest_import: boolean;
  created_at: string;
  updated_at: string;
};

export type Semester = {
  id: string;
  name: string;
  starts_on: string | null;
  ends_on: string | null;
  position: number;
  active: boolean;
  archived: boolean;
  item_count: number;
};

export type Settings = {
  theme: "system" | "dark" | "light";
  display_name: string;
  timezone: string;
  active_semester: string;
  data_dir: string;
  db_path: string;
};

export type Course = {
  id: string;
  semester_id: string;
  name: string;
  code: string | null;
  color: string;
  labels: string[];
  open_count: number;
  done_count: number;
  event_count: number;
};

export type DayGroup = { date: string; items: Item[] };

export type ImportRecord = {
  id: number;
  semester_id: string;
  filename: string;
  at: string;
  added: number;
  updated: number;
  unchanged: number;
  missing: number;
  skipped: number;
  warnings: number;
};

export type Overview = {
  now: string;
  today: string;
  timezone: string;
  semester: Semester;
  overdue: Item[];
  next_days: DayGroup[];
  upcoming_appointments: Item[];
  next_deadline: Item | null;
  open_count: number;
  due_next_7_open: number;
  done_next_7: number;
  not_in_latest_import: number;
  unclear_count: number;
  has_imports: boolean;
  has_items: boolean;
  last_import: ImportRecord | null;
};

export type Week = { start: string; end: string; today: string; days: DayGroup[] };

export type Issue = {
  code: string;
  severity: "info" | "warning";
  line: number | null;
  uid: string | null;
  title: string | null;
  message: string;
};

export type Candidate = {
  uid: string;
  kind: string;
  item_type: string | null;
  type_unclear: boolean;
  title: string;
  course_label: string | null;
  all_day: boolean;
  due_date: string;
  due_time: string | null;
  due_at: string;
  ends_at: string | null;
  location: string | null;
  notes: string | null;
  line: number;
};

export type FieldChange = { field: string; before: string | null; after: string | null };

export type ImportPlan = {
  semester_id: string;
  semester_name: string;
  filename: string;
  file_sha256: string;
  fingerprint: string;
  calendar_name: string | null;
  total_entries: number;
  counts: {
    add: number;
    add_assignments: number;
    add_events: number;
    update: number;
    moved: number;
    unchanged: number;
    missing: number;
    skipped: number;
    warnings: number;
  };
  adds: Candidate[];
  updates: {
    item_id: string;
    uid: string;
    kind: string;
    title: string;
    status: string;
    moved_deadline: boolean;
    reappeared: boolean;
    changes: FieldChange[];
  }[];
  missing: { item_id: string; kind: string; title: string; due_date: string; status: string; already_flagged: boolean }[];
  skipped: Issue[];
  warnings: Issue[];
  new_course_labels: string[];
  in_other_semesters: { semester_id: string; name: string; count: number }[];
  outside_semester_dates: number;
};

export type ImportOutcome = {
  import_id: number;
  change_id: number;
  semester_id: string;
  counts: ImportPlan["counts"];
  added_ids: string[];
  updated_ids: string[];
  flagged_missing_ids: string[];
};

export type Change = {
  id: number;
  at: string;
  actor: "gui" | "cli" | "import" | "upgrade";
  action: string;
  item_id: string | null;
  semester_id: string | null;
  summary: string;
  undone_by: number | null;
  undoable: boolean;
};

export type WriteResult<T> = { changed: boolean; change_id: number | null; item: T };

export type ItemFilter = {
  semester?: string | null;
  kinds?: string[];
  status?: string | null;
  course_id?: string | null;
  search?: string | null;
  due_from?: string | null;
  due_to?: string | null;
  overdue?: boolean;
  unclear_only?: boolean;
  limit?: number | null;
};

export type NewTask = {
  semester: string | null;
  title: string;
  due_date: string;
  due_time: string | null;
  course_id: string | null;
  notes: string | null;
};

export type ItemPatch = Partial<{
  title: string;
  due_date: string;
  due_time: string;
  course_id: string;
  notes: string;
  item_type: string;
  location: string;
}>;

export type Boot = { settings: Settings; semesters: Semester[]; today: string; now: string };

export type CmdError = { code: string; message: string };

export function errorMessage(e: unknown): string {
  if (e && typeof e === "object" && "message" in e) return String((e as CmdError).message);
  return String(e);
}

export type Shopping = {
  section: string | null;
  alternative: { title: string; estimate_cents: number | null } | null;
  upgraded: boolean;
  id:string; title:string; status:"to-buy"|"bought"; category_id:string|null; estimate_cents:number|null; actual_cents:number|null; link:string|null; note:string|null; date:string|null; purchase_date:string|null};
export type ShoppingCategory = {id:string; name:string; color:string; position:number};
export type ShoppingTotals = {remaining_cents:number; spent_cents:number; remaining_unpriced:number; spent_unpriced:number};
export type ShoppingState = {items:Shopping[]; categories:ShoppingCategory[]; totals:ShoppingTotals};
export const SHOPPING_COLORS = ["amber", "teal", "periwinkle", "rose", "moss", "copper", "plum", "sky"] as const;
export type DeletePreview = {id:string; name:string; records:Record<string,number>; safe:boolean; other_active:boolean; revision:number};
export const api = {
  archiveSemester: (id:string,archived:boolean)=>invoke<void>("archive_semester",{id,archived}),
  previewDelete: (id:string)=>invoke<DeletePreview>("preview_delete_semester",{id}),
  deleteSemester: (id:string,preview:DeletePreview)=>invoke<void>("delete_semester",{id,preview}),
  openShoppingLink:(id:string)=>invoke<void>("open_shopping_link",{id}),
  projectState: () => invoke<ProjectState>("project_state"),
  saveProjectRecord: (project:boolean, id:string|null, patch:object, expected?:string) =>
    invoke<WriteResult<Project | ProjectNote>>("save_project_record", {project,id,patch,expected}),
  promoteNote: (id:string, due:string, expected:string) =>
    invoke<WriteResult<ProjectNote>>("promote_note", {id,due,expected}),
  shoppingState: ()=>invoke<ShoppingState>("shopping_state"),
  createShoppingCategory: (name:string,color:string)=>invoke<WriteResult<ShoppingCategory>>("create_shopping_category",{name,color}),
  updateShoppingCategory: (id:string,patch:{name?:string;color?:string})=>invoke<WriteResult<ShoppingCategory>>("update_shopping_category",{id,patch}),
  saveShopping: (id:string|null,patch:Partial<Shopping>)=>invoke<WriteResult<Shopping>>("save_shopping",{id,patch}),

  appState: () => invoke<Boot>("app_state"),
  setSetting: (key: string, value: string) => invoke<Settings>("set_setting", { key, value }),
  createSemester: (name: string, startsOn?: string | null, endsOn?: string | null) =>
    invoke<Semester>("create_semester", { name, startsOn: startsOn || null, endsOn: endsOn || null }),
  updateSemester: (id: string, name?: string | null, startsOn?: string | null, endsOn?: string | null) =>
    invoke<Semester>("update_semester", { id, name: name ?? null, startsOn: startsOn ?? null, endsOn: endsOn ?? null }),
  overview: (semester: string) => invoke<Overview>("overview", { semester }),
  listItems: (filter: ItemFilter) => invoke<Item[]>("list_items", { filter }),
  week: (semester: string, anchor?: string | null) => invoke<Week>("week", { semester, anchor: anchor ?? null }),
  checkIn: (id: string) => invoke<WriteResult<Item>>("check_in", { id }),
  complete: (id: string) => invoke<WriteResult<Item>>("complete_item", { id }),
  reopen: (id: string) => invoke<WriteResult<Item>>("reopen_item", { id }),
  undo: (changeId: number) => invoke<WriteResult<unknown>>("undo_change", { changeId }),
  createAppointment: (appointment: { title: string; due_date: string; due_time: string; location: string; notes: string }) => invoke<WriteResult<Item>>("create_appointment", { appointment }),
  createTask: (task: NewTask) => invoke<WriteResult<Item>>("create_task", { task }),
  updateItem: (id: string, patch: ItemPatch) => invoke<WriteResult<Item>>("update_item", { id, patch }),
  deleteTask: (id: string) => invoke<WriteResult<unknown>>("delete_task", { id }),
  courses: (semester: string) => invoke<Course[]>("courses", { semester }),
  createCourse: (semester: string, name: string, code?: string | null) => invoke<Course>("create_course", { semester, name, code: code || null }),
  updateCourse: (id: string, patch: Partial<{ name: string; code: string; color: string }>) => invoke<Course>("update_course", { id, patch }),
  mergeCourse: (from: string, into: string) => invoke<Course>("merge_course", { from, into }),
  previewImport: (semester: string, filename: string, content: string) =>
    invoke<ImportPlan>("preview_import", { semester, filename, content }),
  commitImport: (semester: string, filename: string, content: string, fingerprint: string) =>
    invoke<ImportOutcome>("commit_import", { semester, filename, content, fingerprint }),
  recentChanges: (limit = 30) => invoke<Change[]>("recent_changes", { limit }),
};

export const COURSE_COLORS = ["sage", "slate", "rust", "sand", "plum"] as const;
export const ITEM_TYPES = ["assignment", "homework", "quiz", "exam", "discussion", "lab", "project", "reading", "paper"] as const;

type ProjectRecord = { id:string; title:string; revision:string; created_at:string; updated_at:string };
export type Project = ProjectRecord & { description:string; color:string; repo:string|null; archived:boolean };
export type ProjectNote = ProjectRecord & {
  project_id:string; body:string; tags:string[]; position:number; kind:string; classification:string;
  status:string; priority:string|null; due:string|null; task_id:string|null;
};
export type ProjectState = {projects:Project[]; notes:ProjectNote[]};
