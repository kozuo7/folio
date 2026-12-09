import type { Toast } from "../state";

export function Toasts({ toasts, onDismiss }: { toasts: Toast[]; onDismiss: (id: number) => void }) {
  return (
    <div className="toasts" role="status" aria-live="polite">
      {toasts.map((t) => (
        <div key={t.id} className={"toast" + (t.tone === "error" ? " error" : "")}>
          <span className="toast-text">{t.text}</span>
          {t.undo && (
            <button
              className="toast-action"
              onClick={async () => {
                onDismiss(t.id);
                await t.undo!();
              }}
            >
              Undo
            </button>
          )}
        </div>
      ))}
    </div>
  );
}
