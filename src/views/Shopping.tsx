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
const priceLabel = (cents: number | null) => cents === null ? "Unpriced" : money(cents);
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

type Block = { key: string; name: string; items: Shopping[]; group?: Group; upgrades?: boolean; part?: number };

function sections(group: Group): Block[] {
  const byName = new Map<string, Shopping[]>();
  for (const item of group.items) {
    const name = item.section || "General";
    if (!byName.has(name)) byName.set(name, []);
    byName.get(name)!.push(item);
  }
  const blocks: Block[] = [...byName].sort(([a], [b]) => a.localeCompare(b))
    .map(([name, items]) => ({ key: "section-" + name, name, items, group }));
  const choices = group.items.filter(i => i.alternative);
  if (choices.length) blocks.push({ key: "upgrades", name: "Upgrade Picks", group, items: choices, upgrades: true });
  return blocks;
}

// Keep small groups intact. Divide only the outliers, then put each block in
// the shortest column. A heading costs about as much space as one row.
function columnsFor(blocks: Block[], count: number, split: boolean) {
  if (count === 1) return [blocks];
  const target = Math.ceil(blocks.reduce((n, b) => n + b.items.length + 1, 0) / count);
  const parts = blocks.flatMap(b => {
    const n = split ? Math.max(1, Math.ceil(b.items.length / target)) : 1;
    const size = Math.ceil(b.items.length / n);
    return Array.from({ length: n }, (_, part) => ({
      ...b, part, items: b.items.slice(part * size, (part + 1) * size),
    }));
  });
  if (parts.length <= count) return parts.map(part => [part]);
  const columns = Array.from({ length: count }, () => ({ height: 0, blocks: [] as Block[] }));
  for (const b of [...parts].sort((a, b) => b.items.length - a.items.length)) {
    const col = columns.reduce((a, c) => c.height < a.height ? c : a);
    col.blocks.push(b);
    col.height += b.items.length + 1;
  }
  return columns.map(c => c.blocks);
}

export function ShoppingView() {
  const { version, refresh, toast, navOpts } = useApp();
  const selectedOnce = useRef(false);
  const [data, setData] = useState<ShoppingState | null>(null);
  const [tab, setTab] = useState<Tab>("to-buy");
  const [layout, setLayout] = useState<Layout>(() => (localStorage.getItem(LAYOUT_KEY) === "grouped" ? "grouped" : "list"));
  const [editing, setEditing] = useState<Shopping | null>(null);
  const [categoryEdit, setCategoryEdit] = useState<CategoryEdit | null>(null);
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(new Set());
  const [focusId, setFocusId] = useState<string | null>(null);
  const [collapsed, setCollapsed] = useState<string[]>([]);
  const content = useRef<HTMLElement>(null);
  const back = useRef<HTMLButtonElement>(null);
  const previous = useRef<string | null>(null);
  const [width, setWidth] = useState(0);
  const [title, setTitle] = useState("");

  useLayoutEffect(() => {
    const el = content.current!;
    const observer = new ResizeObserver(([entry]) => setWidth(entry.contentRect.width));
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  useLayoutEffect(() => {
    setFocusId(null);
    setTab("to-buy");
    selectedOnce.current = false;
    content.current?.closest(".main")?.scrollTo(0, 0);
  }, [navOpts.nonce]);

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

  const focused = groups.find(g => g.id === focusId);
  const mode = tab === "bought" ? "bought" : focused ? "focus" : layout;
  const flat = mode === "list" || mode === "bought";
  const count = Math.max(1, Math.floor((width + 16) / (flat ? 560 : 410)));
  const blocks: Block[] = focused ? sections(focused)
    : flat ? [{ key: "all", name: "", items: visible }]
    : groups.filter(g => g.items.length).map(g => ({ key: g.id, name: g.name, items: g.items, group: g }));
  const columns = columnsFor(blocks, count, !focused);
  const placement = columns.map(col => col.map(b => b.key + "=" + b.items.map(i => i.id)).join(";")).join("|");

  useLayoutEffect(() => {
    const main = content.current?.closest(".main");
    main?.scrollTo(0, 0);
    if (focusId) back.current?.focus({ preventScroll: true });
    else if (previous.current) {
      content.current?.querySelector<HTMLButtonElement>(`[data-category-id="${CSS.escape(previous.current)}"]`)?.focus({ preventScroll: true });
    }
    previous.current = focusId;
  }, [focusId, tab]);

  function chooseLayout(next: Layout) {
    setFocusId(null);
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

  const add = () => save(null, { title, status: tab, category_id: focused?.category?.id ?? null }).then(() => setTitle("")).catch(() => {});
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
    setCollapsed([]);
    setFocusId(group.id);
  }

  const row = (item: Shopping, stack: number) => {
    const at = groupOf.get(item.id);
    return (
      <li key={item.id}>
        <ShoppingRow
          item={item}
          stack={focused ? stack : at?.index ?? 0}
          group={at?.group ?? null}
          tagged={mode === "list"}
          measure={mode + count}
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
        <section ref={content} className="content settings shopping-content" onKeyDown={e => {
          if (e.key === "Escape" && focused && !editing && !categoryEdit) setFocusId(null);
        }}>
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
                setFocusId(null);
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
            <input aria-label="Shopping item" placeholder={focused ? `Add to ${focused.name}…` : "Add something…"} value={title} onChange={(e) => setTitle(e.target.value)} required />
            <button className="btn small">Add</button>
          </form>
          {tab === "to-buy" && data && (
            <div className="shopping-categories">
              <Strip role="toolbar" aria-label="Categories">
                {groups.map((g) => (
                  <button
                    key={g.id}
                    aria-pressed={g.id === focusId}
                    className={"shopping-category" + (g.items.length ? "" : " is-empty") + (g.id === focusId ? " is-on" : "")}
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
          {focused && (
            <div className="shopping-focus" data-cat={focused.color}>
              <button ref={back} className="btn small" onClick={() => setFocusId(null)}>‹ Back</button>
              <h2>{focused.name}</h2>
              <span className="num muted">{focused.items.length} to buy · {money(focused.items.reduce((total, i) => total + (i.estimate_cents ?? 0), 0))} estimated</span>
              {focused.category && <button className="icon-btn" aria-label={`Edit category ${focused.name}`} onClick={() => setCategoryEdit({ category: focused.category })}><IconPencil size={12} /></button>}
            </div>
          )}
          {data && width > 0 && (
            <RowFlight layout={JSON.stringify([mode, focusId, placement, collapsed])} mode={mode === "bought" ? null : mode}>
              {blocks.length && visible.length ? (
                <div className="shopping-blocks">
                  {columns.map((column, index) => (
                    <div className="shopping-column" key={index}>
                      {column.map(b => {
                        const group = b.group;
                        const closed = focused && collapsed.includes(b.key);
                        const known = b.items.filter(i => i.estimate_cents !== null);
                        const heading = <>
                          <i className="shopping-dot" aria-hidden="true" />
                          <span className="ellipsis">{b.name}{b.part ? " · continued" : ""}</span>
                          <span className="num">{b.items.length}</span>
                        </>;
                        return (
                          <section key={b.key + "-" + b.part} className={group ? "shopping-block" : undefined}
                            id={group && !focused && !b.part ? "shopping-block-" + group.id : undefined}
                            data-cat={group?.color} aria-label={b.name || undefined}>
                            {group && (
                              <header className="shopping-block-head" data-flight-chrome data-flight-stack={index}>
                                <h2>
                                  {focused ? (
                                    <button aria-expanded={!closed} onClick={() => setCollapsed(old => old.includes(b.key) ? old.filter(k => k !== b.key) : [...old, b.key])}>
                                      <span aria-hidden="true" className="disclosure">›</span>{heading}
                                    </button>
                                  ) : <button onClick={() => openCategory(group)}>{heading}</button>}
                                </h2>
                                {!focused && group.category && !b.part && (
                                  <button className="icon-btn" aria-label={`Edit category ${group.name}`} title="Rename or recolor" onClick={() => setCategoryEdit({ category: group.category })}>
                                    <IconPencil size={12} />
                                  </button>
                                )}
                                {!b.upgrades && known.length > 0 && <span className="num muted">{money(known.reduce((sum, i) => sum + i.estimate_cents!, 0))}</span>}
                              </header>
                            )}
                            {!closed && <div className="shopping-panel">
                              <div className="shopping-panel-bg" data-flight-chrome data-flight-stack={index} />
                              <ul className="shopping-list">{b.upgrades ? b.items.map(item => (
                                <li key={item.id}>
                                  <button className="shopping-swap" aria-pressed={item.upgraded}
                                    onClick={() => void save(item.id, { upgraded: !item.upgraded }, "Selection updated").catch(() => {})}>
                                    <span>{item.upgraded ? item.title : item.alternative!.title}
                                      <small>{item.upgraded ? "Selected · Restore " : "Replaces "}{item.upgraded ? item.alternative!.title : item.title}</small>
                                    </span>
                                    <span className="num">{priceLabel(item.upgraded ? item.estimate_cents : item.alternative!.estimate_cents)}</span>
                                  </button>
                                </li>
                              )) : b.items.map(item => row(item, index))}</ul>
                            </div>}
                          </section>
                        );
                      })}
                    </div>
                  ))}
                </div>
              ) : <p className="inset-empty muted">{focused ? `Nothing in ${focused.name} yet.` : tab === "bought" ? "Nothing bought yet." : "Nothing to buy."}</p>}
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
  const [alternate, setAlternate] = useState(item.alternative?.title ?? "");
  const [alternatePrice, setAlternatePrice] = useState(priceText(item.alternative?.estimate_cents ?? null));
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
      if (alternate !== (item.alternative?.title ?? "") || alternatePrice !== priceText(item.alternative?.estimate_cents ?? null)) {
        patch.alternative = alternate.trim() ? { title: alternate.trim(), estimate_cents: priceCents(alternatePrice) } : null;
      }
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
        <div className={bought ? "shopping-editor-field" : "shopping-editor-prices"}>
          <label>Section
            <input placeholder="General" maxLength={60} value={draft.section ?? ""} onChange={e => set({ section: e.target.value || null })} />
          </label>
          {!bought && dateField("date", "Date (optional)")}
        </div>
        <div className="shopping-editor-prices">
          {(["estimate_cents", "actual_cents"] as const).map((key) => (
            <label key={key}>
              {key === "estimate_cents" ? "Estimate ($)" : bought ? "Actual price ($)" : "Paid ($)"}
              <input name={key} type="text" inputMode="decimal" placeholder="0.00" value={prices[key]} onChange={(event) => setPrices({ ...prices, [key]: event.target.value })} />
            </label>
          ))}
        </div>
        {!bought && <details>
          <summary>{item.upgraded ? "Standard option" : "Upgrade pick"}</summary>
          <div className="shopping-editor-prices">
            <label>Alternative title<input value={alternate} onChange={e => setAlternate(e.target.value)} /></label>
            <label>Estimate ($)<input inputMode="decimal" value={alternatePrice} onChange={e => setAlternatePrice(e.target.value)} /></label>
          </div>
        </details>}
        {bought && (
          <div className={earlier ? "shopping-editor-prices" : "shopping-editor-field"}>
            {dateField("purchase_date", "Purchase date")}
            {earlier && dateField("date", "Earlier date")}
          </div>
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
