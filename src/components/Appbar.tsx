import type { ReactNode } from "react";

/*
 * The window's unified toolbar. Native KDE chrome stays above it; this bar is the in-app band
 * that holds a quiet context label on the left and the page's few global actions on the right.
 * It sticks to the top of the scrolling content column, so every page gets the same shell.
 */
export function Appbar({ context, label, children }: { context?: ReactNode; label: string; children?: ReactNode }) {
  return (
    <div className="appbar">
      <div className="appbar-context">{context}</div>
      {children && (
        <div className="appbar-actions" role="toolbar" aria-label={label}>
          {children}
        </div>
      )}
    </div>
  );
}
