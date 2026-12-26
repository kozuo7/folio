import { useEffect, useRef, useState, type FormEvent } from "react";
import { api, errorMessage, type Project, type ProjectNote, type ProjectState } from "../api";
import { useApp } from "../state";
import { Appbar } from "../components/Appbar";
import { IconFolder, IconPlus } from "../components/Icons";
import "./projects.css";

const statuses = ["in-progress", "open", "done", "archived"];
const kinds = ["general", "idea", "fix", "next-step", "research"];
const priorities = ["high", "medium", "low"];
const colors = ["teal", "amber", "periwinkle", "rose", "moss", "copper", "plum", "sky"];
const classes = ["note-only", "research", "implementation", "maintenance", "sensitive"];
const label = (s:string) => s.charAt(0).toUpperCase() + s.slice(1).replaceAll("-", " ");
const options = (values:string[]) => values.map(v => <option key={v} value={v}>{label(v)}</option>);
const active = (n:ProjectNote) => n.status === "open" || n.status === "in-progress";
const rank = (n:ProjectNote) => n.priority ? priorities.indexOf(n.priority) : 3;
const byPriority = (a:ProjectNote,b:ProjectNote) => rank(a)-rank(b) || a.position-b.position;
type Editor = {type:"project"; record?:Project} | {type:"note"; record?:ProjectNote} | {type:"promote"; record:ProjectNote};

export function ProjectsView() {
  const {version,refresh,toast,semesterName} = useApp();
  const [data,setData] = useState<ProjectState>();
  const [selected,select] = useState("");
  const [archive,setArchive] = useState(false);
  const [editor,edit] = useState<Editor>();
  const [search,query] = useState("");
  const [status,filter] = useState("active");
  const [order,sort] = useState("priority");
  const [kind,setKind] = useState("");
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    let live = true;
    api.projectState().then(d => {if(live)setData(d)}).catch(e => toast({text:errorMessage(e),tone:"error"}));
    return () => { live=false };
  },[version]);
  const projects = data?.projects ?? [];
  const project = projects.find(p => p.id===selected);
  const notes = (id:string) => (data?.notes ?? []).filter(n => n.project_id===id);
  const all = notes(selected);
  const open = all.filter(active);
  function go(id:string) {
    select(id); query(""); filter("active"); setKind("");
    document.getElementById("main")?.scrollTo(0,0);
    requestAnimationFrame(() => heading.current?.focus());
  }
  function saved(text:string,id:number|null) {
    edit(undefined);
    refresh();
    if(id) toast({text,undo:async () => { try { await api.undo(id); refresh() } catch(e) { toast({text:errorMessage(e),tone:"error"}) } }});
  }
  const q = search.trim().toLowerCase();
  const folders = projects.filter(p => p.archived===archive && [p.title,p.description,p.repo,p.id].join(" ").toLowerCase().includes(q));
  const visible = all.filter(n =>
    (status==="active" ? active(n) : status==="all" || status===n.status) &&
    (!kind || n.kind===kind) && [n.title,n.body,...n.tags,n.id].join(" ").toLowerCase().includes(q)
  ).sort((a,b) => {
    if(order==="status") return statuses.indexOf(a.status)-statuses.indexOf(b.status) || byPriority(a,b);
    if(order==="updated") return b.updated_at.localeCompare(a.updated_at);
    if(order==="position") return a.position-b.position;
    return byPriority(a,b);
  });

  return <div className="page projects">
    <Appbar label="Projects" context={project ?
      <button className="btn ghost" onClick={() => go("")}>‹ Back to Projects</button> :
      <span className="stamp">Personal · All terms</span>}>
      {project && <button className="btn ghost" onClick={() => edit({type:"project",record:project})}>Edit project</button>}
      {!project?.archived && <button className="btn primary new-record" onClick={() => edit(project ? {type:"note"} : {type:"project"})}>
        <IconPlus size={14}/> New {project ? "note" : "project"}
      </button>}
    </Appbar>
    <section className="content project-list" data-cat={project?.color}>
      <header className="page-head">
        <h1 tabIndex={-1} ref={heading} className="page-title">{project && <IconFolder size={22}/>}{project?.title ?? "Projects"}</h1>
        {project?.description && <p className="page-sub">{project.description}</p>}
        {project?.repo && <p className="page-sub repo">{project.repo}</p>}
        <p className="page-sub">{project ? (project.archived ? "Archived · Restore in Edit project to make changes" :
          open.length+" active · "+all.filter(n => n.status==="done").length+" done · "+all.filter(n => n.status==="archived").length+" archived") :
          "Keep ideas, fixes and next steps here until you need them."}</p>
      </header>
      <div className="project-tools">
        <input type="search" aria-label="Search projects or notes" placeholder={project?"Search notes or tags":"Search projects"} value={search} onChange={e=>query(e.target.value)}/>
        {project ? <>
          <select aria-label="Status filter" value={status} onChange={e=>filter(e.target.value)}>{options(["active",...statuses,"all"])}</select>
          <select aria-label="Type filter" value={kind} onChange={e=>setKind(e.target.value)}><option value="">All types</option>{options(kinds)}</select>
          <select aria-label="Sort notes" value={order} onChange={e=>sort(e.target.value)}>{options(["priority","status","updated","position"])}</select>
        </> : <select aria-label="Project filter" value={archive?"archived":"active"} onChange={e=>setArchive(e.target.value==="archived")}>{options(["active","archived"])}</select>}
      </div>
      {!data ? <p>Loading…</p> : !project ? <div className="project-folders">
        {folders.map(p => {
          const backlog = notes(p.id).filter(active).sort(byPriority);
          return <button key={p.id} className="project-folder" data-cat={p.color} onClick={()=>go(p.id)}>
            <IconFolder size={21}/><strong>{p.title}</strong><small>{backlog.length} active</small>
            <span>{backlog[0] ? "Next · "+backlog[0].title : p.description || "No active notes"}</span>
          </button>
        })}
        {!folders.length && <p className="project-empty">{q?"No matching projects.":archive?"No archived projects.":"Create a project to collect your first notes."}</p>}
      </div> : <div className="project-notes" key={selected}>
        {visible.map(n => <article key={n.id} className="project-note">
          <button className="note-detail" onClick={()=>edit({type:"note",record:n})}>
            <small><b>{label(n.kind)}</b> · {label(n.status)}{n.priority && <span data-priority={n.priority}> · {label(n.priority)} priority</span>}{n.due && " · Due "+n.due}</small>
            <strong>{n.title}</strong>
            {n.body && <span className="note-excerpt">{n.body}</span>}
            <small>{label(n.classification)}{n.tags.map(t=>"   #"+t)}{n.task_id && " · Task "+n.task_id}</small>
          </button>
          {!project.archived && <div className="note-actions">
            <button className="btn small" onClick={async()=>{
              try {
                const result=await api.saveProjectRecord(false,n.id,{status:active(n)?"done":"open"},n.revision);
                saved(active(n)?"Note completed":"Note reopened",result.change_id);
              } catch(e){toast({tone:"error",text:errorMessage(e)})}
            }}>{active(n)?"Done":"Reopen"}</button>
            {!n.task_id && n.status!=="archived" && <button className="btn ghost small promote" onClick={()=>edit({type:"promote",record:n})}>Create task…</button>}
          </div>}
        </article>)}
        {!visible.length && <p className="project-empty">{all.length?"No notes match these filters.":"No notes yet. A title is enough to start."}</p>}
      </div>}
    </section>
    {editor && <RecordEditor editor={editor} projects={projects} project={project} semester={semesterName} close={()=>edit(undefined)}
      saved={(id,change,text)=>{saved(text,change); if(id)go(id)}}/>}
  </div>
}

function RecordEditor({editor,projects,project,semester,close,saved}:{
  editor:Editor; projects:Project[]; project?:Project; semester:string; close:()=>void;
  saved:(id:string,change:number|null,text:string)=>void;
}) {
  const dialog=useRef<HTMLDialogElement>(null);
  const [error,setError]=useState("");
  const [busy,setBusy]=useState(false);
  const record=editor.record;
  const folder=editor.type==="project";
  const p=folder ? editor.record : undefined;
  const n=!folder ? editor.record : undefined;
  const promote=editor.type==="promote";
  const readOnly=!folder && project?.archived;
  const title=promote?"Create task":(record?"Edit ":"New ")+(folder?"project":"note");
  useEffect(()=>{
    const d=dialog.current!;
    d.showModal();
    return ()=>d.close();
  },[]);
  async function submit(e:FormEvent<HTMLFormElement>){
    e.preventDefault();
    if(busy || readOnly)return;
    if(!folder && !project){setError("The project was removed. Copy your edits before closing.");return}
    const data=new FormData(e.currentTarget);
    const get=(k:string)=>String(data.get(k)??"");
    const patch=folder ? {title:get("title"),description:get("description"),repo:get("repo")||null,color:get("color"),archived:data.has("archived")} :
      {title:get("title"),body:get("body"),project_id:get("project_id"),tags:get("tags").split(",").map(t=>t.trim()).filter(Boolean),
       kind:get("kind"),status:get("status"),priority:get("priority")||null,classification:get("classification"),position:Number(get("position")),due:get("due")||null};
    setBusy(true);
    try {
      const r=promote ? await api.promoteNote(editor.record.id,get("due"),editor.record.revision) :
        await api.saveProjectRecord(folder,record?.id??null,patch,record?.revision);
      saved(folder ? r.item.id : "",r.change_id,promote?"Task created":folder?"Project saved":"Note saved");
    } catch(err){ setError(errorMessage(err)); setBusy(false) }
  }
  return <dialog ref={dialog} className="project-editor" aria-labelledby="editor-title" onCancel={e=>{e.preventDefault();if(!busy)close()}}>
    <form onSubmit={submit}>
      <h2 id="editor-title">{readOnly?"View note":title}</h2>
      {record && !promote && <p className="record-meta">{record.id} · Updated {new Date(record.updated_at).toLocaleString()}</p>}
      <fieldset disabled={busy||readOnly}>
        {promote ? <p className="wide">Add “{n?.title}” as an all-day task in {semester}. The note and its status stay independent.</p> :
          <label className="wide">Title<input autoFocus required name="title" maxLength={200} defaultValue={record?.title}/></label>}
        {folder ? <>
          <label className="wide">Description<textarea name="description" rows={3} maxLength={500} defaultValue={p?.description}/></label>
          <label className="wide">Local repository · reference only<input name="repo" placeholder="/path/to/repository" defaultValue={p?.repo??""}/></label>
          <label>Color<select name="color" defaultValue={p?.color}>{options(colors)}</select></label>
          {p && <label className="archive-check"><input type="checkbox" name="archived" defaultChecked={p.archived}/> Archived</label>}
        </> : <>
          {!promote && <>
            <label className="wide">Note<textarea name="body" rows={5} maxLength={4000} defaultValue={n?.body}/></label>
            <label>Project<select name="project_id" defaultValue={n?.project_id??project?.id}>{projects.filter(x=>!x.archived||x.id===n?.project_id).map(x=><option key={x.id} value={x.id}>{x.title}</option>)}</select></label>
            <label>Tags · comma separated<input name="tags" defaultValue={n?.tags.join(", ")}/></label>
            <label>Type<select name="kind" defaultValue={n?.kind}>{options(kinds)}</select></label>
            <label>Status<select name="status" defaultValue={n?.status??"open"}>{options(["open","in-progress","done","archived"])}</select></label>
            <label>Priority<select name="priority" defaultValue={n?.priority??""}><option value="">None</option>{options(priorities)}</select></label>
          </>}
          <label>Due date{!promote && " · optional"}<input name="due" min="2000-01-01" max="2100-12-31" type="date" required={promote} defaultValue={n?.due??""}/></label>
          {!promote && <>
            <label>Classification<select name="classification" defaultValue={n?.classification}>{options(classes)}</select></label>
            <label>Position<input name="position" type="number" min="0" max="2147483647" required defaultValue={n?.position??0}/></label>
            <p className="wide">Stored locally. No status or classification authorizes execution.</p>
          </>}
        </>}
      </fieldset>
      {error && <p role="alert">{error}</p>}
      <footer><button className="btn ghost" type="button" disabled={busy} onClick={close}>{readOnly?"Close":"Cancel"}</button>
        {!readOnly && <button className="btn primary" disabled={busy}>{promote?"Create task":"Save"}</button>}</footer>
    </form>
  </dialog>
}
