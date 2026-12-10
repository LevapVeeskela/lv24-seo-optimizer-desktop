export const WINDOWS=[7,14,21,28] as const;
export interface DraftFields {
  hypothesis:string;dataset:string;start:string;days:number;mde:string;pretrend:string;pairs:string;
}
/** A locale-independent calendar date; never normalize invalid days or years. */
export function validDraftStart(value:string):boolean {
  if(!/^\d{4}-\d{2}-\d{2}$/.test(value)||value.startsWith("0000"))return false;
  const start=new Date(value+"T00:00:00Z");
  return Number.isFinite(start.getTime())&&start.toISOString().slice(0,10)===value;
}
export function buildProtocolDraft(v:DraftFields):string|null {
  if(!v.hypothesis.trim()||Array.from(v.hypothesis).length>2000||!(/^[a-f0-9]{64}$/).test(v.dataset)||
    !validDraftStart(v.start)||!WINDOWS.some(d=>d===v.days))return null;
  const mde=Number(v.mde),max_pretrend=Number(v.pretrend);
  if(!v.mde.trim()||!v.pretrend.trim()||!Number.isFinite(mde)||!Number.isFinite(max_pretrend)||
    mde<=0||mde>1000000||max_pretrend<=0||max_pretrend>mde)return null;
  const lines=v.pairs.split(/\r?\n/).filter(s=>s.trim());
  if(lines.length<1||lines.length>200)return null;
  const seen=new Set<string>(),origins=new Set<string>();
  const pairs:{treatment:string;control:string}[]=[];
  for(const line of lines){
    const cols=line.split("\t");
    if(cols.length!==2)return null;
    const [treatment,control]=cols.map(s=>s.trim());
    for(const page of [treatment,control]){
      if(!page||page.length>4096||seen.has(page))return null;
      try{
        const u=new URL(page);
        if(!["https:","http:"].includes(u.protocol)||u.username||u.password||u.hash)return null;
        origins.add(u.origin);
      }catch{return null;}
      seen.add(page);
    }
    pairs.push({treatment,control});
  }
  if(origins.size!==1)return null;
  const content=JSON.stringify({version:1,hypothesis:v.hypothesis,dataset_id:v.dataset,pre1_start:v.start,
    window_days:v.days,metric:"clicks_per_page_day",direction:"increase",mde,max_pretrend,pairs,
    stopping_rule:"fixed_three_windows_no_early_stop"},null,2)+"\n";
  return new TextEncoder().encode(content).length<=2000000?content:null;
}
export async function draftIdentity(content:string){
  const bytes=new TextEncoder().encode(content);
  const digest=await globalThis.crypto.subtle.digest("SHA-256",bytes);
  const sha256=Array.from(new Uint8Array(digest),b=>b.toString(16).padStart(2,"0")).join("");
  return {name:"draft-"+sha256+".json",sha256,bytes:bytes.length};
}
export function matchesDraftReceipt(v:unknown,expected:Awaited<ReturnType<typeof draftIdentity>>):boolean{
  if(typeof v!=="object"||v===null)return false;
  const r=v as Record<string,unknown>;
  return r.name===expected.name&&r.sha256===expected.sha256&&r.bytes===expected.bytes;
}
