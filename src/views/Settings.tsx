import { useEffect, useState, useRef } from "react";
import { api, errorMessage, type Change, type Semester, type DeletePreview } from "../api";
import { Appbar } from "../components/Appbar";
import { instantLocal } from "../lib/format";
import { useApp } from "../state";
import { Segmented } from "./Assignments";

/*
 * A preferences pane: one centred column of grouped forms. Each group is a rounded inset list
 * whose rows put the label and its explanation on the left and the control on the right.
 */
export function SettingsView({onClose}:{onClose:()=>void}) {
  const dialog=useRef<HTMLDialogElement>(null);
  const closing=useRef(false);
  const closeTimer=useRef<number>();
  useEffect(()=>{
    dialog.current?.showModal();
    return ()=>window.clearTimeout(closeTimer.current);
  },[]);
  const finishClose=()=>{
    window.clearTimeout(closeTimer.current);
    dialog.current?.close();
    onClose();
  };
  const close=()=>{
    if(closing.current)return;
    closing.current=true;
    if(window.matchMedia("(prefers-reduced-motion: reduce)").matches){finishClose();return;}
    dialog.current?.classList.add("preferences-closing");
    // Keep native modality and focus containment until the short exit completes.
    closeTimer.current=window.setTimeout(finishClose,180);
  };

  const { boot, reloadBoot, toast, version, refresh } = useApp();
  const s = boot.settings;
  const [name, setName] = useState(s.display_name);
  const [changes, setChanges] = useState<Change[]>([]);
  const [section,setSection]=useState("general");
  const [newTerm, setNewTerm] = useState("");

  useEffect(() => setName(s.display_name), [s.display_name]);
  useEffect(() => {
    api.recentChanges(12).then(setChanges).catch(() => {});
  }, [version]);

  const set = async (key: string, value: string) => {
    try {
      await api.setSetting(key, value);
      await reloadBoot();
    } catch (e) {
      toast({ text: errorMessage(e), tone: "error" });
    }
  };

  return (
    <dialog ref={dialog} className="preferences-dialog" role="dialog" aria-modal="true" aria-label="Settings" onCancel={e=>{e.preventDefault();close()}} onAnimationEnd={e=>{if(e.target===dialog.current&&e.animationName==="preferences-out")finishClose()}}>
      <Appbar label="Settings" context={<p className="stamp">Folio 0.1</p>}><button className="btn small" onClick={close}>Done</button></Appbar>
      <div className="page-body">
        <section className="content settings">
          <header className="page-head">
            <h1 className="page-title">Settings</h1>
          </header>

          <Segmented label="Preferences" value={section} onChange={setSection} options={[["general","General"],["terms","Semesters"],["advanced","Advanced"],["help","Help"]]}/>
          {section==="general" && <><section className="setting-group" aria-labelledby="appearance-h">
            <h2 id="appearance-h" className="group-h">
              Appearance
            </h2>
            <div className="form-group">
              <div className="setting">
                <div>
                  <p className="setting-label">Theme</p>
                  <p className="muted">System follows your KDE color scheme.</p>
                </div>
                <Segmented
                  label="Theme"
                  value={s.theme}
                  onChange={(v) => set("theme", v)}
                  options={[
                    ["system", "System"],
                    ["dark", "Dark"],
                    ["light", "Light"],
                  ]}
                />
              </div>
              <div className="setting">
                <div>
                  <p className="setting-label">Greeting name</p>
                  <p className="muted">Shown as “Your day, {name.trim() || "…"}.” on Overview.</p>
                </div>
                <input className="setting-input" value={name} maxLength={40} aria-label="Greeting name" onChange={(e) => setName(e.target.value)} onBlur={() => name !== s.display_name && set("display_name", name)} onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()} />
              </div>
            </div>
          </section>

          <button className="btn" onClick={()=>setSection("terms")}>Manage semesters…</button></>}
          {section==="terms" && <section className="setting-group" aria-labelledby="terms-h">
            <h2 id="terms-h" className="group-h">
              Terms
            </h2>
            <div className="form-group">
              <div className="term-row head" aria-hidden="true">
                <span>Name</span>
                <span>Starts</span>
                <span>Ends</span>
                <span>ID</span>
                <span />
              </div>
              <div className="terms">
                {boot.semesters.map((t) => (
                  <TermRow key={t.id} term={t} onSaved={reloadBoot} />
                ))}
              </div>
              <form
                className="inline-form term-add"
                onSubmit={async (e) => {
                  e.preventDefault();
                  if (!newTerm.trim()) return;
                  try {
                    await api.createSemester(newTerm.trim());
                    setNewTerm("");
                    await reloadBoot();
                    refresh();
                  } catch (err) {
                    toast({ text: errorMessage(err), tone: "error" });
                  }
                }}
              >
                <input value={newTerm} onChange={(e) => setNewTerm(e.target.value)} placeholder="New term, e.g. Summer 2027" aria-label="New term name" maxLength={60} />
                <button className="btn small" type="submit">
                  Add term
                </button>
              </form>
            </div>
            <p className="group-foot">Each term keeps its own imports, courses and tasks. Dates are optional; when set, an import warns about items outside them. A term's ID stays the same when you rename it, so CLI commands keep working.</p>
          </section>

          }
          {section==="advanced" && <><section className="setting-group" aria-labelledby="data-h">
            <h2 id="data-h" className="group-h">
              Data
            </h2>
            <div className="form-group">
              <div className="setting stacked">
                <div>
                  <p className="setting-label">Location</p>
                  <p className="muted">Everything stays on this computer, in one SQLite file. The folio command uses the same file.</p>
                </div>
                <div className="path-row">
                  <code className="path" data-testid="db-path">{s.db_path}</code>
                  <button
                    className="btn small"
                    onClick={async () => {
                      try {
                        await navigator.clipboard.writeText(s.db_path);
                        toast({ text: "Path copied" });
                      } catch {
                        toast({ text: "Couldn't copy; select the path instead.", tone: "error" });
                      }
                    }}
                  >
                    Copy
                  </button>
                </div>
              </div>
              <div className="setting">
                <div>
                  <p className="setting-label">Time zone</p>
                  <p className="muted">All-day dates are kept as calendar days; timed deadlines are shown in this zone.</p>
                </div>
                <span className="num setting-value">{s.timezone}</span>
              </div>
            </div>
            <p className="group-foot">Privacy: no accounts, no network, no analytics. Imported calendar text is stored as plain data and never run.</p>
          </section>

          </>}
          {section==="help" && <section className="setting-group" aria-labelledby="keys-h">
            <h2 id="keys-h" className="group-h">
              Keyboard shortcuts
            </h2>
            <ul className="form-group shortcut-list">
              <li>
                <span>Commands and search</span>
                <kbd>Ctrl K</kbd>
              </li>
              <li>
                <span>Search assignments</span>
                <kbd>Ctrl F</kbd>
              </li>
              <li>
                <span>New task</span>
                <kbd>Ctrl N</kbd>
              </li>
              <li>
                <span>Import .ics</span>
                <kbd>Ctrl I</kbd>
              </li>
              <li>
                <span>Switch view</span>
                <kbd>Ctrl 1–6</kbd>
              </li>
              <li>
                <span>Mark the focused row done</span>
                <kbd>X</kbd>
              </li>
            </ul>
          </section>

          }
          {section==="advanced" &&           <section className="setting-group" aria-labelledby="activity-h">
            <h2 id="activity-h" className="group-h">
              Recent changes
            </h2>
            {changes.length === 0 ? (
              <div className="form-group inset-empty">
                <p className="muted">No changes yet.</p>
              </div>
            ) : (
              <ul className="log form-group">
                {changes.map((c) => (
                  <li key={c.id} className={c.undone_by ? "undone" : ""}>
                    <span className="log-at num">{instantLocal(c.at)}</span>
                    <span className="log-actor">{c.actor === "cli" ? "CLI" : c.actor === "gui" ? "App" : c.actor}</span>
                    <span className="log-summary ellipsis">{c.summary}</span>
                    {c.undoable && (
                      <button
                        className="link-line small"
                        onClick={async () => {
                          try {
                            await api.undo(c.id);
                            refresh();
                          } catch (e) {
                            toast({ text: errorMessage(e), tone: "error" });
                          }
                        }}
                      >
                        Undo
                      </button>
                    )}
                  </li>
                ))}
              </ul>
            )}
          </section>
        }
        </section>
      </div>
    </dialog>
  );
}

function TermRow({ term, onSaved }: { term: Semester; onSaved: () => Promise<void> }) {
  const { toast, refresh } = useApp();
  const [preview,setPreview]=useState<DeletePreview|null>(null);
  const [name, setName] = useState(term.name);
  const [starts, setStarts] = useState(term.starts_on ?? "");
  const [ends, setEnds] = useState(term.ends_on ?? "");
  useEffect(() => {
    setName(term.name);
    setStarts(term.starts_on ?? "");
    setEnds(term.ends_on ?? "");
  }, [term]);
  const dirty = name !== term.name || starts !== (term.starts_on ?? "") || ends !== (term.ends_on ?? "");
  return (
    <div><form
      className="term-row"
      onSubmit={async (e) => {
        e.preventDefault();
        try {
          await api.updateSemester(term.id, name, starts, ends);
          await onSaved();
          toast({ text: `Saved ${name}` });
        } catch (err) {
          toast({ text: errorMessage(err), tone: "error" });
        }
      }}
    >
      <input value={name} onChange={(e) => setName(e.target.value)} aria-label={`Name of ${term.name}`} maxLength={60} />
      <input value={starts} onChange={(e) => setStarts(e.target.value)} placeholder="Start date" title="Start date, YYYY-MM-DD" aria-label={`Start date of ${term.name}`} className="num" />
      <input value={ends} onChange={(e) => setEnds(e.target.value)} placeholder="End date" title="End date, YYYY-MM-DD" aria-label={`End date of ${term.name}`} className="num" />
      <code className="term-id" title={term.id}>
        {term.id}
      </code>
      <button className="btn small" type="submit" disabled={!dirty}>
        Save
      </button>
    </form>
    <div className="setting"><span className="muted">{term.archived?"Archived":term.active?"Active":"Available"}</span><button className="btn small" onClick={async()=>{try{await api.archiveSemester(term.id,!term.archived);await onSaved();refresh()}catch(e){toast({text:errorMessage(e),tone:"error"})}}}>{term.archived?"Restore":"Archive"}</button><button className="btn small" onClick={async()=>{try{setPreview(await api.previewDelete(term.id))}catch(e){toast({text:errorMessage(e),tone:"error"})}}}>Delete…</button></div>
    {preview&&<div className="setting stacked"><strong>Delete {preview.name}?</strong><p>{Object.entries(preview.records).map(([k,v])=>v+" "+k).join(" · ")}</p><p className="muted">{preview.safe?"Only this empty term will be removed.":!preview.other_active?"Keep at least one usable term.":"Contains records; archive instead."}</p><div><button className="btn small" onClick={()=>setPreview(null)}>Cancel</button> <button className="btn small" disabled={!preview.safe} onClick={async()=>{try{await api.deleteSemester(term.id,preview);setPreview(null);await onSaved();refresh()}catch(e){setPreview(null);toast({text:errorMessage(e),tone:"error"})}}}>Confirm permanent deletion</button></div></div>}
    </div>
  );
}
