import { createContext, useContext } from "react";
import type { Boot, Item } from "./api";

export type View = "overview" | "assignments" | "calendar" | "courses" | "settings" | "import" | "shopping" | "projects";

export type Toast = { id: number; text: string; undo?: () => Promise<void>; tone?: "plain" | "error" };

export type PendingFile = { name: string; content: string } | null;

export type AppCtx = {
  boot: Boot;
  semester: string;
  semesterName: string;
  version: number;
  view: View;
  navigate: (v: View, opts?: { focusSearch?: boolean; selectId?: string; course?: string }) => void;
  navOpts: { focusSearch?: boolean; selectId?: string; course?: string; nonce: number };
  setSemester: (id: string) => Promise<void>;
  refresh: () => void;
  reloadBoot: () => Promise<void>;
  toast: (t: Omit<Toast, "id">) => void;
  toggleItem: (item: Item) => Promise<void>;
  openTaskEditor: (item: Item | null, defaults?: Partial<{ due_date: string; course_id: string }>) => void;
  openImport: (file?: PendingFile) => void;
  pendingFile: PendingFile;
  clearPendingFile: () => void;
  pickFile: () => void;
};

export const Ctx = createContext<AppCtx | null>(null);

export function useApp(): AppCtx {
  const c = useContext(Ctx);
  if (!c) throw new Error("no app context");
  return c;
}
