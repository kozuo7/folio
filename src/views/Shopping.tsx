import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { api, errorMessage, SHOPPING_COLORS, type Shopping, type ShoppingCategory, type ShoppingState, type WriteResult } from "../api";
import { useApp } from "../state";
import { longDate, shortDate } from "../lib/format";
import { IconCheck, IconClose, IconLink, IconPencil, IconPlus } from "../components/Icons";
import { Appbar } from "../components/Appbar";
import { RowFlight } from "../components/RowFlight";
import { Segmented } from "./Assignments";

type Tab = Shopping["status"];
type Layout = "list" | "grouped";
type Group = { id: string; category: ShoppingCategory | null; name: string; color: string; items: Shopping[] };
type CategoryEdit = { category: ShoppingCategory | null; assignTo?: (id: string) => void };

const UNCATEGORIZED = "uncategorized";
const LAYOUT_KEY = "folio.shopping.layout";

const money = (n: number) => new Intl.NumberFormat("en-US", { style: "currency", currency: "USD" }).format(n / 100);
const priceText = (cents: number | null) => (cents === null ? "" : (cents / 100).toFixed(2));
const priceCents = (text: string): number | null => {
  const value = text.trim();
  if (!value) return null;
  if (!/^(?:[0-9]+(?:\.[0-9]{0,2})?|\.[0-9]{1,2})$/.test(value)) throw new Error("Enter a dollar amount with up to two decimal places.");
  const [dollars, fraction = ""] = value.split(".");
  const cents = Number(dollars || "0") * 100 + Number(fraction.padEnd(2, "0"));
  if (!Number.isSafeInteger(cents) || cents > 100000000000) throw new Error("Enter an amount no greater than $1,000,000,000.00.");
  return cents;
};

export function ShoppingView() {
  const { version, refresh, toast, navOpts } = useApp();
  const selectedOnce = useRef(false);
  const [data, setData] = useState<ShoppingState | null>(null);
  const [tab, setTab] = useState<Tab>("to-buy");
  const [layout, setLayout] = useState<Layout>(() => (localStorage.getItem(LAYOUT_KEY) === "grouped" ? "grouped" : "list"));
  const [editing, setEditing] = useState<Shopping | null>(null);
  const [categoryEdit, setCategoryEdit] = useState<CategoryEdit | null>(null);
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(new Set());
  const [jump, setJump] = useState<{ id: string } | null>(null);
  const [title, setTitle] = useState("");

  useEffect(() => {
    // Refreshes can overlap; only the newest one may land.
    let stale = false;
    api.shoppingState()
      .then((next) => {
        if (stale) return;
        setData(next);
        const selected = next.items.find((i) => i.id === navOpts.selectId);
        if (selected && !selectedOnce.current) {
          selectedOnce.current = true;
          setTab(selected.status);
          setEditing(selected);
        }
      })
      .catch((e) => !stale && toast({ text: errorMessage(e), tone: "error" }));
    return () => {
      stale = true;
    };
  }, [version, toast, navOpts.selectId]);

  const groups = useMemo<Group[]>(() => {
    const open = data?.items.filter((i) => i.status === "to-buy") ?? [];
    const known = data?.categories ?? [];
    const ids = new Set(known.map((c) => c.id));
    return [
      ...known.map((c) => ({ id: c.id, category: c, name: c.name, color: c.color, items: open.filter((i) => i.category_id === c.id) })),
      { id: UNCATEGORIZED, category: null, name: "Uncategorized", color: "none", items: open.filter((i) => !i.category_id || !ids.has(i.category_id)) },
    ];
  }, [data]);

  const groupOf = useMemo(() => {
    const map = new Map<string, { group: Group; index: number }>();
    groups.forEach((group, index) => group.items.forEach((i) => map.set(i.id, { group, index })));
    return map;
  }, [groups]);

  const visible = useMemo(() => {
    const items = data?.items.filter((i) => i.status === tab) ?? [];
    // Bought reads as a history: newest purchase first, undated ones after.
    return tab === "bought" ? [...items].sort((a, b) => (b.purchase_date ?? "").localeCompare(a.purchase_date ?? "")) : items;
  }, [data, tab]);

  const blocks = groups.filter((g) => g.items.length > 0);
  const mode = tab === "bought" ? "bought" : layout;
  const placement =
    mode === "grouped"
      ? blocks.map((g) => `${g.id}=${g.items.map((i) => i.id)}`).join(";")
      : visible.map((i) => i.id).join(",");

  useEffect(() => {
    if (!jump) return;
    const block = document.getElementById(`shopping-block-${jump.id}`);
    block?.focus({ preventScroll: true });
    block?.scrollIntoView({ block: "nearest", behavior: matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" });
  }, [jump]);

  function chooseLayout(next: Layout) {
    localStorage.setItem(LAYOUT_KEY, next);
    setLayout(next);
  }

  function saved(text: string, result: WriteResult<unknown>) {
    refresh();
    const change = result.change_id;
    toast({
      text,
      undo: change
        ? async () => {
            await api.undo(change);
            refresh();
          }
        : undefined,
    });
  }

  async function save(id: string | null, patch: Partial<Shopping>, text = "Shopping saved", reportError = true) {
    try {
      saved(text, await api.saveShopping(id, patch));
    } catch (e) {
      if (reportError) toast({ text: errorMessage(e), tone: "error" });
      throw e;
    }
  }

  const add = () => save(null, { title, status: tab }).then(() => setTitle("")).catch(() => {});
  const setStatus = (item: Shopping) => {
    const status: Tab = item.status === "bought" ? "to-buy" : "bought";
    void save(item.id, { status }, status === "bought" ? `Bought “${item.title}”` : `Moved “${item.title}” to To Buy`).catch(() => {});
  };
  const toggleNote = (id: string) =>
    setExpanded((old) => {
      const next = new Set(old);
      if (!next.delete(id)) next.add(id);
      return next;
    });

  function openCategory(group: Group) {
    if (!group.items.length) return toast({ text: `Nothing in ${group.name} yet.` });
    chooseLayout("grouped");
    setJump({ id: group.id });
  }

  const row = (item: Shopping) => {
    const at = groupOf.get(item.id);
    return (
      <li key={item.id}>
        <ShoppingRow
          item={item}
          stack={at?.index ?? 0}
          group={at?.group ?? null}
          tagged={mode === "list"}
          measure={mode}
          expanded={expanded.has(item.id)}
          onToggleNote={() => toggleNote(item.id)}
          onStatus={() => setStatus(item)}
          onEdit={() => setEditing(item)}
          onLink={() => api.openShoppingLink(item.id).catch((e) => toast({ text: errorMessage(e), tone: "error" }))}
        />
      </li>
    );
  };

  const totals = data?.totals;
  return (
    <div className="page">
      <Appbar label="Shopping" context={<p className="stamp">Personal · All terms</p>} />
      <div className="page-body">
        <section className="content settings shopping-content">
          <h1 className="page-title">Shopping</h1>
          <div className="form-group setting shopping-totals">
            <div>
              Estimated remaining <strong>{money(totals?.remaining_cents ?? 0)}</strong>
              <p className="muted">{totals?.remaining_unpriced ?? 0} unpriced</p>
            </div>
            <div>
              Actual spent <strong>{money(totals?.spent_cents ?? 0)}</strong>
              <p className="muted">{totals?.spent_unpriced ?? 0} unpriced</p>
            </div>
          </div>
          <div className="shopping-tabs">
            <Segmented<Tab>
              label="Shopping status"
              value={tab}
              onChange={(next) => {
                setEditing(null);
                setTab(next);
              }}
              options={[
                ["to-buy", "To Buy"],
                ["bought", "Bought"],
              ]}
            />
            {tab === "to-buy" && (
              <Segmented<Layout>
                label="To Buy view"
                value={layout}
                onChange={chooseLayout}
                options={[
                  ["list", "List"],
                  ["grouped", "Grouped"],
                ]}
              />
            )}
          </div>
          <form
            className="inline-form shopping-add"
            onSubmit={(e) => {
              e.preventDefault();
              void add();
            }}
          >
            <input aria-label="Shopping item" placeholder="Add something…" value={title} onChange={(e) => setTitle(e.target.value)} required />
            <button className="btn small">Add</button>
          </form>
          {tab === "to-buy" && data && (
            <div className="shopping-categories">
              <Strip role="toolbar" aria-label="Categories">
                {groups.map((g) => (
                  <button
                    key={g.id}
                    className={"shopping-category" + (g.items.length ? "" : " is-empty")}
                    data-cat={g.color}
                    data-category-id={g.id}
                    aria-label={`${g.name}, ${g.items.length} to buy`}
                    onClick={() => openCategory(g)}
                  >
                    <i className="shopping-dot" aria-hidden="true" />
                    {g.name}
                    <span className="num">{g.items.length}</span>
                  </button>
                ))}
              </Strip>
              <button className="icon-btn" aria-label="New category" title="New category" onClick={() => setCategoryEdit({ category: null })}>
                <IconPlus size={14} />
              </button>
            </div>
          )}
          {data && (
            <RowFlight layout={`${mode}|${placement}`} mode={mode === "bought" ? null : mode}>
              {mode === "grouped" && blocks.length > 0 ? (
                <div className="shopping-blocks">
                  {blocks.map((g) => {
                    const index = groups.indexOf(g);
                    const known = g.items.filter((i) => i.estimate_cents !== null);
                    return (
                      <section key={g.id} id={`shopping-block-${g.id}`} className="shopping-block" data-cat={g.color} aria-labelledby={`shopping-head-${g.id}`} tabIndex={-1}>
                        <header className="shopping-block-head" data-flight-chrome data-flight-stack={index}>
                          <h2 id={`shopping-head-${g.id}`}>
                            <i className="shopping-dot" aria-hidden="true" />
                            <span className="ellipsis">{g.name}</span>
                            <span className="num">{g.items.length}</span>
                          </h2>
                          {g.category && (
                            <button className="icon-btn" aria-label={`Edit category ${g.name}`} title="Rename or recolor" onClick={() => setCategoryEdit({ category: g.category })}>
                              <IconPencil size={12} />
                            </button>
                          )}
                          {known.length > 0 && <span className="num muted">{money(known.reduce((sum, i) => sum + i.estimate_cents!, 0))}</span>}
                        </header>
                        <div className="shopping-panel">
                          <div className="shopping-panel-bg" data-flight-chrome data-flight-stack={index} />
                          <ul className="shopping-list">{g.items.map(row)}</ul>
                        </div>
                      </section>
                    );
                  })}
                </div>
              ) : (
                <div className="shopping-panel">
                  <div className="shopping-panel-bg" data-flight-chrome />
                  {visible.length ? <ul className="shopping-list">{visible.map(row)}</ul> : <p className="inset-empty muted">{tab === "bought" ? "Nothing bought yet." : "Nothing to buy."}</p>}
                </div>
              )}
            </RowFlight>
          )}
          {editing && data && (
            <ShoppingEditor
              key={editing.id}
              item={editing}
              categories={data.categories}
              onCategory={setCategoryEdit}
              onDismiss={() => setEditing((current) => (current === editing ? null : current))}
              onSave={(patch) => save(editing.id, patch, undefined, false)}
            />
          )}
          {categoryEdit && (
            <CategoryEditor
              category={categoryEdit.category}
              taken={data?.categories.map((c) => c.color) ?? []}
              onDismiss={() => setCategoryEdit(null)}
              onSave={async (name, color) => {
                const target = categoryEdit.category;
                const result = target ? await api.updateShoppingCategory(target.id, { name, color }) : await api.createShoppingCategory(name, color);
                saved(target ? "Category saved" : `Added category ${result.item.name}`, result);
                categoryEdit.assignTo?.(result.item.id);
              }}
            />
          )}
        </section>
      </div>
    </div>
  );
}

/** One row of category buttons: the wheel scrolls it sideways, and it fades where there's more. */
function Strip({ children, ...rest }: React.HTMLAttributes<HTMLDivElement>) {
  const strip = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = strip.current!;
    const mark = () => {
      el.toggleAttribute("data-before", el.scrollLeft > 1);
      el.toggleAttribute("data-after", el.scrollLeft + el.clientWidth < el.scrollWidth - 1);
    };
    const wheel = (e: WheelEvent) => {
      if (el.scrollWidth <= el.clientWidth || Math.abs(e.deltaY) <= Math.abs(e.deltaX)) return;
      e.preventDefault();
      el.scrollLeft += e.deltaY;
    };
    mark();
    const resized = new ResizeObserver(mark);
    resized.observe(el);
    el.addEventListener("scroll", mark);
    el.addEventListener("wheel", wheel, { passive: false });
    return () => {
      resized.disconnect();
      el.removeEventListener("scroll", mark);
      el.removeEventListener("wheel", wheel);
    };
  }, [children]);
  // Keep the chosen category in sight.
  const shown = useRef<string | null>(null);
  useEffect(() => {
    const chosen = strip.current?.querySelector('[aria-checked="true"]');
    if (!chosen || chosen.textContent === shown.current) return;
    shown.current = chosen.textContent;
    chosen.scrollIntoView({ block: "nearest", inline: "nearest" });
  });
  return (
    <div className="shopping-strip" ref={strip} {...rest}>
      {children}
    </div>
  );
}

function ShoppingRow({ item, stack, group, tagged, measure, expanded, onToggleNote, onStatus, onEdit, onLink }: {
  item: Shopping;
  stack: number;
  group: Group | null;
  tagged: boolean;
  measure: string;
  expanded: boolean;
  onToggleNote: () => void;
  onStatus: () => void;
  onEdit: () => void;
  onLink: () => void;
}) {
  const bought = item.status === "bought";
  const main = bought ? item.actual_cents : (item.estimate_cents ?? item.actual_cents);
  const aside = bought
    ? item.actual_cents === null && item.estimate_cents !== null ? `${money(item.estimate_cents)} est.` : null
    : item.actual_cents !== null ? "paid" + (item.estimate_cents !== null ? ` ${money(item.actual_cents)}` : "") : null;
  return (
    <div className="shopping-row" data-flight={item.id} data-flight-stack={stack} data-cat={group?.color ?? "none"}>
      <button
        className={"check shopping-check" + (bought ? " checked" : "")}
        role="checkbox"
        aria-checked={bought}
        aria-label={bought ? `Move ${item.title} back to To Buy` : `Mark ${item.title} bought`}
        title={bought ? "Move back to To Buy" : "Mark bought"}
        data-control="check"
        onClick={onStatus}
      >
        {bought && <IconCheck size={12} />}
      </button>
      <div className="shopping-row-main">
        <p className="shopping-title">{item.title}</p>
        {item.note && <Note text={item.note} measure={measure} expanded={expanded} onToggle={onToggleNote} title={item.title} />}
        {bought && (
          <p className="shopping-when">
            {item.purchase_date ? `Purchase date: ${longDate(item.purchase_date)}` : "No purchase date"}
            {item.date && item.date !== item.purchase_date && ` · Dated ${longDate(item.date)}`}
          </p>
        )}
      </div>
      <div className="shopping-row-side">
        {tagged && group?.category && <span className="shopping-tag">{group.name}</span>}
        {!bought && item.date && <span className="shopping-date">{shortDate(item.date)}</span>}
        {(main !== null || aside) && (
          <span className="shopping-price num">
            {main !== null && money(main)}
            {aside && <small>{aside}</small>}
          </span>
        )}
        {bought && main === null && !aside && <span className="shopping-date">No price</span>}
        {item.link && (
          <button className="icon-btn" data-control="link" aria-label={`Open link for ${item.title}`} title="Open link" onClick={onLink}>
            <IconLink size={14} />
          </button>
        )}
        <button className="icon-btn" data-control="edit" data-shopping-edit={item.id} aria-label={`Edit ${item.title}`} title="Edit" onClick={onEdit}>
          <IconPencil size={14} />
        </button>
      </div>
    </div>
  );
}

/** One muted line; “More” only appears when the line is actually cut off. */
function Note({ text, measure, expanded, onToggle, title }: { text: string; measure: string; expanded: boolean; onToggle: () => void; title: string }) {
  const line = useRef<HTMLSpanElement>(null);
  const [clipped, setClipped] = useState(false);
  useLayoutEffect(() => {
    if (expanded) return;
    const check = () => line.current && setClipped(text.trim().includes("\n") || line.current.scrollWidth > line.current.clientWidth + 1);
    check();
    window.addEventListener("resize", check);
    return () => window.removeEventListener("resize", check);
  }, [text, measure, expanded]);
  return (
    <p className={"shopping-note" + (expanded ? " is-open" : "")}>
      <span ref={line}>{text}</span>
      {(clipped || expanded) && (
        <button data-control="note" aria-expanded={expanded} aria-label={`${expanded ? "Show less of" : "Show all of"} the note on ${title}`} onClick={onToggle}>
          {expanded ? "Less" : "More"}
        </button>
      )}
    </p>
  );
}

function ShoppingEditor({ item, categories, onCategory, onDismiss, onSave }: {
  item: Shopping;
  categories: ShoppingCategory[];
  onCategory: (edit: CategoryEdit) => void;
  onDismiss: () => void;
  onSave: (patch: Partial<Shopping>) => Promise<unknown>;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const titleInput = useRef<HTMLInputElement>(null);
  const submitting = useRef(false);
  const [draft, setDraft] = useState(item);
  const [prices, setPrices] = useState({
    estimate_cents: priceText(item.estimate_cents),
    actual_cents: priceText(item.actual_cents),
  });
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const set = (patch: Partial<Shopping>) => setDraft((old) => ({ ...old, ...patch }));
  const current = categories.find((c) => c.id === draft.category_id) ?? null;
  const bought = item.status === "bought";
  // Worth showing only when it says something the purchase date doesn't.
  const earlier = item.date !== null && item.date !== item.purchase_date;

  useLayoutEffect(() => {
    const element = dialog.current!;
    element.showModal();
    titleInput.current?.focus({ preventScroll: true });
    return () => {
      element.close();
      // Look the row up again: it may have moved to another block while the dialog was open.
      document.querySelector<HTMLButtonElement>(`[data-shopping-edit="${CSS.escape(item.id)}"]`)?.focus({ preventScroll: true });
    };
  }, [item.id]);

  async function submit() {
    if (submitting.current) return;
    setError("");
    try {
      const next = { ...draft, estimate_cents: priceCents(prices.estimate_cents), actual_cents: priceCents(prices.actual_cents) };
      // Send only what was edited here, so a CLI change made meanwhile isn't overwritten.
      const patch = Object.fromEntries(Object.entries(next).filter(([k, v]) => v !== item[k as keyof Shopping])) as Partial<Shopping>;
      submitting.current = true;
      setSaving(true);
      if (Object.keys(patch).length) await onSave(patch);
      onDismiss();
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      submitting.current = false;
      setSaving(false);
    }
  }

  const dateField = (key: "date" | "purchase_date", label: string) => (
    <label>
      {label}
      <input name={key} type="date" data-empty={draft[key] ? undefined : ""} value={draft[key] ?? ""} onChange={(e) => set({ [key]: e.target.value || null })} />
    </label>
  );

  return (
    <dialog
      ref={dialog}
      className="shopping-dialog"
      aria-labelledby="shopping-edit-title"
      onCancel={(event) => {
        event.preventDefault();
        onDismiss();
      }}
      onKeyDown={(event) => event.stopPropagation()}
    >
      <form
        className="shopping-editor"
        onSubmit={(event) => {
          event.preventDefault();
          void submit();
        }}
      >
        <header className="shopping-editor-header">
          <h2 id="shopping-edit-title">Edit Item</h2>
          <button className="btn small" type="button" aria-label="Close Edit Item" onClick={onDismiss}>
            <IconClose size={14} />
          </button>
        </header>
        <label>
          Title
          <input ref={titleInput} value={draft.title} required onChange={(event) => set({ title: event.target.value })} />
        </label>
        <div className="shopping-editor-field">
          <div className="shopping-editor-label">
            <span id="shopping-category-label">Category</span>
            {current && (
              <button type="button" className="shopping-text-btn" onClick={() => onCategory({ category: current })}>
                Edit “{current.name}”
              </button>
            )}
          </div>
          <div className="shopping-categories">
            <Strip role="radiogroup" aria-labelledby="shopping-category-label">
              {[...categories, { id: null, name: "Uncategorized", color: "none" }].map((c) => {
                const on = c.id === (current?.id ?? null);
                return (
                  <button key={c.id ?? UNCATEGORIZED} type="button" role="radio" aria-checked={on} className={"shopping-category" + (on ? " is-on" : "")} data-cat={c.color} onClick={() => set({ category_id: c.id })}>
                    <i className="shopping-dot" aria-hidden="true" />
                    {c.name}
                  </button>
                );
              })}
            </Strip>
            <button type="button" className="icon-btn" aria-label="New category" title="New category" onClick={() => onCategory({ category: null, assignTo: (id) => set({ category_id: id }) })}>
              <IconPlus size={14} />
            </button>
          </div>
        </div>
        <div className="shopping-editor-prices">
          {(["estimate_cents", "actual_cents"] as const).map((key) => (
            <label key={key}>
              {key === "estimate_cents" ? "Estimate ($)" : bought ? "Actual price ($)" : "Paid ($)"}
              <input name={key} type="text" inputMode="decimal" placeholder="0.00" value={prices[key]} onChange={(event) => setPrices({ ...prices, [key]: event.target.value })} />
            </label>
          ))}
        </div>
        {bought ? (
          <div className={earlier ? "shopping-editor-prices" : "shopping-editor-field"}>
            {dateField("purchase_date", "Purchase date")}
            {earlier && dateField("date", "Earlier date")}
          </div>
        ) : (
          dateField("date", "Date (optional)")
        )}
        <label>
          Link
          <input type="url" value={draft.link ?? ""} onChange={(event) => set({ link: event.target.value || null })} />
        </label>
        <label>
          Note
          <textarea rows={2} value={draft.note ?? ""} onChange={(event) => set({ note: event.target.value || null })} />
        </label>
        {error && (
          <p className="shopping-editor-error" role="alert">
            {error}
          </p>
        )}
        <footer className="shopping-editor-actions">
          <button className="btn" type="button" onClick={onDismiss}>
            Cancel
          </button>
          <button className="btn primary" type="submit" disabled={saving}>
            Save
          </button>
        </footer>
      </form>
    </dialog>
  );
}

function CategoryEditor({ category, taken, onDismiss, onSave }: {
  category: ShoppingCategory | null;
  taken: string[];
  onDismiss: () => void;
  onSave: (name: string, color: string) => Promise<void>;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [name, setName] = useState(category?.name ?? "");
  const [color, setColor] = useState(category?.color ?? SHOPPING_COLORS.find((c) => !taken.includes(c)) ?? SHOPPING_COLORS[0]);
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);

  useLayoutEffect(() => {
    const element = dialog.current!;
    const opener = document.activeElement as HTMLElement | null;
    element.showModal();
    element.querySelector("input")?.focus({ preventScroll: true });
    return () => {
      element.close();
      if (opener?.isConnected) opener.focus({ preventScroll: true });
    };
  }, []);

  async function submit() {
    if (saving) return;
    setSaving(true);
    setError("");
    try {
      await onSave(name, color);
      onDismiss();
    } catch (e) {
      setError(errorMessage(e));
      setSaving(false);
    }
  }

  return (
    <dialog
      ref={dialog}
      className="shopping-dialog shopping-category-dialog"
      aria-labelledby="shopping-category-title"
      onCancel={(e) => {
        e.preventDefault();
        onDismiss();
      }}
      onKeyDown={(e) => e.stopPropagation()}
    >
      <form
        className="shopping-editor"
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
      >
        <header className="shopping-editor-header">
          <h2 id="shopping-category-title">{category ? "Edit Category" : "New Category"}</h2>
        </header>
        <label>
          Name
          <input name="category-name" value={name} maxLength={40} required onChange={(e) => setName(e.target.value)} />
        </label>
        <div className="shopping-swatches" role="radiogroup" aria-label="Color">
          {SHOPPING_COLORS.map((c) => (
            <button key={c} type="button" role="radio" aria-checked={color === c} aria-label={c} title={c} data-cat={c} onClick={() => setColor(c)} />
          ))}
        </div>
        {error && (
          <p className="shopping-editor-error" role="alert">
            {error}
          </p>
        )}
        <footer className="shopping-editor-actions">
          <button className="btn" type="button" onClick={onDismiss}>
            Cancel
          </button>
          <button className="btn primary" type="submit" disabled={saving}>
            {category ? "Save" : "Add"}
          </button>
        </footer>
      </form>
    </dialog>
  );
}
