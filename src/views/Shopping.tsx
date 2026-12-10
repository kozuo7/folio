import {useEffect,useState,useRef} from "react";
import {api,errorMessage,type Shopping} from "../api";
import {useApp} from "../state";
import {Appbar} from "../components/Appbar";
import {Segmented} from "./Assignments";
const money=(n:number)=>new Intl.NumberFormat("en-US",{style:"currency",currency:"USD"}).format(n/100);
const priceText=(cents:number|null)=>cents===null?"":(cents/100).toFixed(2);
const priceCents=(text:string):number|null=>{
 const value=text.trim();
 if(!value)return null;
 if(!/^(?:[0-9]+(?:\.[0-9]{0,2})?|\.[0-9]{1,2})$/.test(value))throw new Error("Enter a dollar amount with up to two decimal places.");
 const [dollars,fraction=""]=value.split(".");
 const cents=Number(dollars||"0")*100+Number(fraction.padEnd(2,"0"));
 if(!Number.isSafeInteger(cents)||cents>100000000000)throw new Error("Enter an amount no greater than $1,000,000,000.00.");
 return cents;
};
const blank={title:"",status:"to-buy",estimate_cents:null,actual_cents:null,link:null,note:null,date:null};
export function ShoppingView(){
 const {version,refresh,toast,navOpts}=useApp();
 const selectedOnce=useRef(false);
 const [items,setItems]=useState<Shopping[]>([]);
 const [tab,setTab]=useState("to-buy");
 const [editing,setEditing]=useState<Shopping|null>(null);
 const [prices,setPrices]=useState({estimate_cents:"",actual_cents:""});
 const [tabMotion,setTabMotion]=useState(false);
 function edit(item:Shopping){
  setPrices({estimate_cents:priceText(item.estimate_cents),actual_cents:priceText(item.actual_cents)});
  setEditing(item);
 }
 const [title,setTitle]=useState("");
 const [totals,setTotals]=useState({remaining_cents:0,spent_cents:0,remaining_unpriced:0,spent_unpriced:0});
 useEffect(()=>{Promise.all([api.shopping(),api.shoppingTotals()]).then(([i,t])=>{setItems(i);setTotals(t);const selected=i.find(x=>x.id===navOpts.selectId);if(selected&&!selectedOnce.current){selectedOnce.current=true;setTab(selected.status);edit(selected)}}).catch(e=>toast({text:errorMessage(e),tone:"error"}))},[version,toast,navOpts.selectId]);
 async function save(id:string|null,patch:Partial<Shopping>){
  try{const r=await api.saveShopping(id,patch);refresh();setEditing(null);setTitle("");toast({text:"Shopping saved",undo:r.change_id?async()=>{await api.undo(r.change_id!);refresh()}:undefined})}catch(e){toast({text:errorMessage(e),tone:"error"})}
 }
 return <div className="page"><Appbar label="Shopping" context={<p className="stamp">Personal · All terms</p>}/><div className="page-body"><section className="content settings shopping-content">
 <h1 className="page-title">Shopping</h1>
 <div className="form-group setting shopping-totals"><div>Estimated remaining <strong>{money(totals.remaining_cents)}</strong><p className="muted">{totals.remaining_unpriced} unpriced</p></div><div>Actual spent <strong>{money(totals.spent_cents)}</strong><p className="muted">{totals.spent_unpriced} unpriced</p></div></div>
 <div className="shopping-tabs"><Segmented label="Shopping status" value={tab} onChange={value=>{if(value!==tab){setTabMotion(true);setTab(value)}}} options={[["to-buy","To buy"],["waiting","Waiting"],["bought","Bought"]]}/></div>
 <form className="inline-form shopping-add" onSubmit={e=>{e.preventDefault();save(null,{...blank,title,status:tab})}}><input aria-label="Shopping item" placeholder="Add something…" value={title} onChange={e=>setTitle(e.target.value)} required/><button className="btn small">Add</button></form>
 <div key={tab} className={"form-group shopping-list"+(tabMotion?" shopping-list-in":"")} onAnimationEnd={()=>setTabMotion(false)}>{items.filter(i=>i.status===tab).map(i=><div className="setting shopping-row" key={i.id}><div className="shopping-row-main"><strong>{i.title}</strong><p className="muted">{i.date||"No date"} · {i.estimate_cents===null?"No estimate":money(i.estimate_cents)+" est."}{i.actual_cents===null?"":" · "+money(i.actual_cents)+" actual"}</p></div><select aria-label={"Status of "+i.title} value={i.status} onChange={e=>save(i.id,{status:e.target.value})}><option value="to-buy">To buy</option><option value="waiting">Waiting</option><option value="bought">Bought</option></select>{i.link&&<button className="btn small" onClick={()=>api.openShoppingLink(i.id).catch(e=>toast({text:errorMessage(e),tone:"error"}))}>Open link</button>}<button className="btn small" onClick={()=>edit(i)}>Edit</button></div>)}{!items.some(i=>i.status===tab)&&<p className="inset-empty muted">Nothing here yet.</p>}</div>
 {editing&&<form className="form-group shopping-editor" onSubmit={e=>{e.preventDefault();const {id,...patch}=editing;try{save(id,{...patch,estimate_cents:priceCents(prices.estimate_cents),actual_cents:priceCents(prices.actual_cents)})}catch(err){toast({text:errorMessage(err),tone:"error"})}}}>
 <label>Title<input value={editing.title} required onChange={e=>setEditing({...editing,title:e.target.value})}/></label>
 {(["estimate_cents","actual_cents"] as const).map(k=><label key={k}>{k==="estimate_cents"?"Estimate ($)":"Actual ($)"}<input type="text" inputMode="decimal" placeholder="0.00" value={prices[k]} onChange={e=>setPrices({...prices,[k]:e.target.value})}/></label>)}
 {(["date","link","note"] as const).map(k=><label key={k}>{k==="date"?"Date":k==="link"?"Link":"Note"}<input type={k==="date"?"date":k==="link"?"url":"text"} value={editing[k]??""} onChange={e=>setEditing({...editing,[k]:e.target.value||null})}/></label>)}
 <button className="btn" type="submit">Save</button> <button className="btn" type="button" onClick={()=>setEditing(null)}>Cancel</button></form>}
 </section></div></div>
}
