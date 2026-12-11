import { digest, type parseActionCatalogue } from "./actionCatalogue";
type Catalogue=NonNullable<Awaited<ReturnType<typeof parseActionCatalogue>>>;
export const PROVIDERS=["local","openai","groq","mistral"] as const;
export type ReviewProvider=(typeof PROVIDERS)[number];
export interface LocalAgents {plannerModel:string;reviewerModel:string;plannerPort:number;reviewerPort:number;plannerProvider?:ReviewProvider;reviewerProvider?:ReviewProvider;requireTopTier?:boolean;}
const alias=(v:string)=>/^[a-zA-Z0-9][a-zA-Z0-9._:/-]{0,127}$/.test(v);
const port=(v:number)=>Number.isInteger(v)&&v>=1&&v<=65535;
export const validReviewAgents=(v:LocalAgents)=>{
  const a=v.plannerProvider??"local",b=v.reviewerProvider??"local";
  return PROVIDERS.includes(a)&&PROVIDERS.includes(b)&&alias(v.plannerModel)&&alias(v.reviewerModel)&&
    (a!==b||v.plannerModel!==v.reviewerModel)&&port(v.plannerPort)&&port(v.reviewerPort)&&
    (a==="local"||v.plannerPort===1234)&&(b==="local"||v.reviewerPort===1234);
};
export const validLocalAgents=(v:LocalAgents)=>(v.plannerProvider??"local")==="local"&&(v.reviewerProvider??"local")==="local"&&validReviewAgents(v);
const record=(v:unknown):v is Record<string,unknown>=>typeof v==="object"&&v!==null&&!Array.isArray(v);
const count=(v:unknown):v is number=>typeof v==="number"&&Number.isSafeInteger(v)&&v>=0;
const sha=(v:unknown):v is string=>typeof v==="string"&&/^[a-f0-9]{64}$/.test(v);
const kinds=["review_observed_failure","collect_missing_evidence","review_resolution_candidate","review_historical_receipt"];
type Usage={prompt_tokens:number;completion_tokens:number;total_tokens:number};
function usage(v:unknown,agents:number):Usage|null{
  if(!record(v)||!count(v.prompt_tokens)||!count(v.completion_tokens)||!count(v.total_tokens)||
    v.prompt_tokens>4096*agents||v.completion_tokens>256*agents||
    v.total_tokens!==v.prompt_tokens+v.completion_tokens)return null;
  return {prompt_tokens:v.prompt_tokens,completion_tokens:v.completion_tokens,total_tokens:v.total_tokens};
}
/** Validate the failure accounting against the ordered, at-most-two selected adapters. */
export function parseReviewAttempts(raw:unknown,models:LocalAgents){
  if(!validReviewAgents(models)||!record(raw)||Object.keys(raw).length!==6)return null;
  const started=raw.model_http_attempts_started,cloud=raw.cloud_http_attempts_started,validated=raw.validated_model_responses;
  const providers=[models.plannerProvider??"local",models.reviewerProvider??"local"];
  if(!count(started)||started>2||!count(validated)||validated>started||
    !count(cloud)||cloud!==providers.slice(0,started).filter(p=>p!=="local").length||
    raw.cloud_billing_possible!==(cloud>0)||raw.all_started_responses_validated!==(started===validated))return null;
  if(!record(raw.validated_reported_usage)||Object.keys(raw.validated_reported_usage).length!==3)return null;
  const totals=usage(raw.validated_reported_usage,validated);
  if(!totals)return null;
  return {started,cloud,validated,totals,possible:cloud>0,allValidated:started===validated};
}
const same=(a:unknown,b:unknown)=>JSON.stringify(a)===JSON.stringify(b);

export async function parseConsilium(data:unknown,meta:unknown,catalogue:Catalogue,models:LocalAgents){
  try{
    const providers=[models.plannerProvider??"local",models.reviewerProvider??"local"];
    if(!validReviewAgents(models)||!record(data)||!record(meta)||
      data.profile!=="bounded_review_action_plan_v1"||data.graph_sha256!==catalogue.graphSha||
      data.catalogue_sha256!==catalogue.catalogueSha||data.execution_authorized!==false||
      data.site_wide_complete!==false||data.candidate_count!==catalogue.total||
      data.omitted_actions!==0||catalogue.omitted!==0||!Array.isArray(data.candidates)||
      data.candidates.length!==catalogue.candidates.length||!data.candidates.length||
      !record(data.budget)||data.budget.max_actions!==10||data.budget.model_calls!==2||
      data.budget.writes!==0||data.budget.external_tool_calls!==0||
      meta.request_count!==2||typeof meta.truncated!=="boolean"||
      !Array.isArray(data.review_context)||data.review_context.length!==data.candidates.length||
      !sha(data.review_context_sha256)||await digest(data.review_context)!==data.review_context_sha256||
      !record(data.agent_review))return null;
    if(await digest({graph_sha256:catalogue.graphSha,budget:10,actions:data.candidates})!==catalogue.catalogueSha)return null;
    const r=data.agent_review;
    if(r.profile!==(models.requireTopTier?"typed_evidence_consensus_top_tier_v1":"typed_evidence_consensus_v1")||r.cloud_model_calls!==providers.filter(p=>p!=="local").length||
      r.consensus_is_not_authorization!==true||r.max_reported_prompt_tokens!==8192||
      r.max_requested_completion_tokens!==512||!Array.isArray(r.agents)||r.agents.length!==2)return null;
    const ids=catalogue.candidates.map(c=>c.id);
    const agents:{role:string;provider:ReviewProvider;model:string;selected:string[];usage:Usage}[]=[];
    for(const [i,a] of r.agents.entries()){
      const role=i===0?"planner":"reviewer",model=i===0?models.plannerModel:models.reviewerModel;
      if(!record(a)||a.provider!==providers[i]||a.model!==model||a.role!==role||
        !Array.isArray(a.selected_action_ids)||new Set(a.selected_action_ids).size!==a.selected_action_ids.length||
        !a.selected_action_ids.every(id=>sha(id)&&ids.includes(id)))return null;
      const u=usage(a.usage,1);if(!u)return null;
      agents.push({role,provider:providers[i],model,selected:a.selected_action_ids,usage:u});
    }
    const [a,b]=agents;
    const common=ids.filter(id=>a.selected.includes(id)&&b.selected.includes(id));
    const disputed=ids.filter(id=>a.selected.includes(id)!==b.selected.includes(id));
    const lowest=Math.max(-1,...catalogue.candidates.filter(c=>common.includes(c.id)).map(c=>kinds.indexOf(c.kind)));
    const top=Math.min(...catalogue.candidates.map(c=>kinds.indexOf(c.kind)));
    const required=catalogue.candidates.filter(c=>kinds.indexOf(c.kind)===top).map(c=>c.id);
    const missing=required.filter(id=>!common.includes(id));
    if(models.requireTopTier){
      if(!record(r.priority_coverage)||r.priority_coverage.status!==(missing.length?"missing":"complete")||
        !same(r.priority_coverage.required_action_ids,required)||!same(r.priority_coverage.missing_action_ids,missing))return null;
    }else if(r.priority_coverage!==undefined)return null;
    const gap=catalogue.candidates.filter(c=>!common.includes(c.id)&&
      (kinds.indexOf(c.kind)<lowest||(models.requireTopTier&&common.length>0&&missing.includes(c.id)))).map(c=>c.id);
    const status=!common.length?"no_consensus":gap.length?"priority_gap":disputed.length?"partial_consensus":"validated";
    if(r.status!==status||!same(r.disputed_action_ids,disputed)||!same(r.priority_gap_action_ids,gap)||
      r.priority_check!==(gap.length?"gap":common.length?"passed":"abstained")||
      data.proposal_validated!==!!common.length||meta.truncated!==(status!=="validated"))return null;
    if(common.length){
      if(!Array.isArray(data.selected_actions)||data.selected_actions.length!==common.length||
        await digest(data.selected_actions)!==await digest(data.candidates.filter(c=>record(c)&&common.includes(String(c.id)))))return null;
    }else if(data.selected_actions!==null)return null;
    const total=usage(r.total_usage,2);
    if(!total||!Object.entries(total).every(([k,v])=>v===a.usage[k as keyof Usage]+b.usage[k as keyof Usage]))return null;
    return {status,agents,common,disputed,gap,total,coverage:models.requireTopTier?{required,missing}:null};
  }catch{return null;}
}
