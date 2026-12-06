export type GateState = "passed" | "failed" | "unknown";
export interface Snapshot {
  sha256: string;
  bytes: number;
  state: "observed" | "unknown";
}
export interface GateRow {
  key: string;
  severity?: string;
  before: number;
  after: number;
  incompleteBefore?: number;
  incompleteAfter?: number;
  change: string;
  blocking: boolean;
}
export interface RegressionGate {
  state: GateState;
  baseline: Snapshot;
  candidate: Snapshot;
  rows: GateRow[] | null;
  exit: 0 | 5 | 6;
}
const markupRules = ["title-missing","meta-description-missing","h1-missing","image-alt-missing","image-loading-conflict"];
const types = ["Article","NewsArticle","BlogPosting","Event","Organization","Product","Offer","BreadcrumbList","FAQPage","Recipe","JobPosting","VideoObject","LocalBusiness","Course","SoftwareApplication"];
function record(v:unknown):v is Record<string,unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}
function count(v:unknown,max=500000):v is number {
  return typeof v === "number" && Number.isSafeInteger(v) && v>=0 && v<=max;
}
function snapshot(v:unknown):Snapshot|null {
  if (!record(v) || typeof v.sha256!=="string" || !/^[a-f0-9]{64}$/.test(v.sha256) || !count(v.bytes) || (v.state!=="observed" && v.state!=="unknown")) return null;
  return {sha256:v.sha256,bytes:v.bytes,state:v.state};
}
export function parseRegression(v:unknown,meta:Record<string,unknown>,schema:boolean):RegressionGate|null {
  if (!record(v) || v.profile !== (schema?"literal_jsonld_v1":"single_page_markup_v1") || (!schema && v.fail_on!=="medium")) return null;
  const baseline=snapshot(v.baseline),candidate=snapshot(v.candidate);
  if (!baseline || !candidate) return null;
  const state=v.state, blocking=schema?v.blocking_types:v.blocking_rules;
  if (state==="unknown") {
    if (v.changes!==null || blocking!==null || meta.gate_exit_code!==5 || meta.complete!==false || meta.truncated!==true || (baseline.state==="observed" && candidate.state==="observed")) return null;
    return {state,baseline,candidate,rows:null,exit:5};
  }
  if ((state!=="passed" && state!=="failed") || baseline.state!=="observed" || candidate.state!=="observed" || !Array.isArray(v.changes) || !Array.isArray(blocking) || meta.gate_exit_code!==(state==="passed"?0:6) || meta.complete!==true || meta.truncated!==false) return null;
  const keys=schema?types:markupRules;
  if (v.changes.length!==keys.length || blocking.some(k=>typeof k!=="string" || !keys.includes(k)) || new Set(blocking).size!==blocking.length) return null;
  const seen=new Set<string>(),rows:GateRow[]=[];
  for(const row of v.changes) {
    if(!record(row)) return null;
    const key=schema?row.type:row.rule_id;
    if(typeof key!=="string" || !keys.includes(key) || seen.has(key)) return null;
    seen.add(key);
    if(schema) {
      const {baseline_declared:b,candidate_declared:c,baseline_incomplete:bi,candidate_incomplete:ci}=row;
      if(!count(b,1000)||!count(c,1000)||!count(bi,b)||!count(ci,c)||row.declaration_loss!==(c<b)||row.incomplete_increased!==(ci>bi)||typeof row.field_check_applicable!=="boolean") return null;
      const block=c<b||ci>bi;
      if(block!==blocking.includes(key)) return null;
      rows.push({key,before:b,after:c,incompleteBefore:bi,incompleteAfter:ci,change:block?"increased":"unchanged",blocking:block});
    } else {
      const {baseline_count:b,candidate_count:c,severity}=row;
      if(!count(b)||!count(c)||typeof severity!=="string"||!["critical","high","medium","low"].includes(severity)) return null;
      const change=c>b?(b===0?"new":"increased"):c<b?"reduced":"unchanged";
      const block=c>b&&severity!=="low";
      if(row.change!==change||block!==blocking.includes(key)) return null;
      rows.push({key,severity,before:b,after:c,change,blocking:block});
    }
  }
  if((blocking.length>0)!==(state==="failed")) return null;
  return {state,baseline,candidate,rows,exit:state==="passed"?0:6};
}
