export interface ExperimentResult {
  digest:string;
  verdict:string;
  observed:number;
  missing:number;
  low:number;
  reasons:string[];
  confounders:Record<string,string>;
}
export interface ExperimentStatus {
  state:string;
  declared:number;
  start:string;
  days:number;
  results:ExperimentResult[];
  terminal:null | {decision:string;reason:string;digest:string};
}
const record=(v:unknown):v is Record<string,unknown>=>typeof v==="object"&&v!==null&&!Array.isArray(v);
const sha=(v:unknown):v is string=>typeof v==="string"&&/^[a-f0-9]{64}$/.test(v);
const count=(v:unknown):v is number=>typeof v==="number"&&Number.isSafeInteger(v)&&v>=0;
const confounders=["algorithm_change","cohort_interference","concurrent_release","tracking_change"];
export function parseExperimentStatus(value:unknown,protocol:string,truncated:unknown):ExperimentStatus|null {
  if(!record(value)||!sha(protocol)||value.profile!=="local_experiment_lifecycle_v1"||
    value.protocol_sha256!==protocol||!sha(value.dataset_id)||
    value.automatic_actions_authorized!==false||value.trusted_preregistration_timestamp!==false||
    value.selected_result_sha256!==null||!count(value.declared_pairs)||value.declared_pairs<1||
    !count(value.window_days)||value.window_days<1||typeof value.pre1_start!=="string"||
    !/^\d{4}-\d{2}-\d{2}$/.test(value.pre1_start)||!Array.isArray(value.results)||
    value.results.length>32||value.result_count!==value.results.length||typeof truncated!=="boolean")return null;
  const state=value.results.length===0?"registered":value.results.length===1?"evaluated":"multiple_results";
  if(value.state!==state)return null;
  const results:ExperimentResult[]=[];
  let last="";
  let incomplete=state!=="evaluated";
  for(const row of value.results){
    if(!record(row)||!sha(row.result_sha256)||row.result_sha256<=last||
      row.artifact_name!==`result-${protocol}-${row.result_sha256}.json`||
      !Array.isArray(row.collection_ids)||row.collection_ids.length!==3||
      !row.collection_ids.every(sha)||new Set(row.collection_ids).size!==3||
      typeof row.verdict!=="string"||!["inconclusive","observed_gain_above_mde","observed_gain_below_mde"].includes(row.verdict)||
      !record(row.counts)||row.counts.declared_pairs!==value.declared_pairs||
      !count(row.counts.observed_pairs)||!count(row.counts.missing_pairs)||!count(row.counts.low_baseline_pairs)||
      row.counts.observed_pairs+row.counts.missing_pairs+row.counts.low_baseline_pairs!==value.declared_pairs||
      !Array.isArray(row.limitations_reasons)||!row.limitations_reasons.every(r=>typeof r==="string"&&r.length>0&&r.length<=128)||
      typeof row.truncated!=="boolean"||row.truncated!==(row.verdict==="inconclusive")||
      row.truncated!==(row.limitations_reasons.length>0)||!record(row.confounders)||
      Object.keys(row.confounders).length!==confounders.length)return null;
    const c:Record<string,string>={};
    for(const key of confounders){
      const v=row.confounders[key];
      if(typeof v!=="string"||!["clear","unknown","present"].includes(v))return null;
      c[key]=v;
    }
    last=row.result_sha256;incomplete ||= row.truncated;
    results.push({digest:last,verdict:row.verdict,observed:row.counts.observed_pairs,
      missing:row.counts.missing_pairs,low:row.counts.low_baseline_pairs,reasons:row.limitations_reasons,confounders:c});
  }
  if(incomplete!==truncated)return null;
  let terminal:ExperimentStatus["terminal"]=null;
  if(value.terminal!==undefined){
    const t=value.terminal;
    if(!record(t)||t.profile!=="local_experiment_terminal_v1"||
      t.protocol_sha256!==protocol||!sha(t.decision_sha256)||
      t.automatic_actions_authorized!==false||t.trusted_timestamp!==false||
      !Array.isArray(t.result_sha256s)||
      JSON.stringify(t.result_sha256s)!==JSON.stringify(results.map(r=>r.digest))||
      typeof t.reason!=="string"||
      !((t.decision==="completed"&&results.length>0&&t.reason==="review_finished")||
        (t.decision==="cancelled"&&results.length===0&&["intervention_cancelled","data_unavailable","protocol_error"].includes(t.reason))))return null;
    terminal={decision:t.decision,reason:t.reason,digest:t.decision_sha256};
  }
  return {state,declared:value.declared_pairs,start:value.pre1_start,days:value.window_days,results,terminal};
}

export type ExperimentDecision = "completed" | "cancelled";
export type ExperimentReason = "review_finished" | "intervention_cancelled" | "data_unavailable" | "protocol_error";
export function parseExperimentDecision(data:unknown,meta:unknown,protocol:string,decision:ExperimentDecision,reason:ExperimentReason,results:string[],recorded:boolean,expected?:string){
  if(!sha(protocol)||!record(data)||!record(meta)||data.profile!=="local_experiment_terminal_v1"||
    data.protocol_sha256!==protocol||data.decision!==decision||data.reason!==reason||
    !Array.isArray(data.result_sha256s)||JSON.stringify(data.result_sha256s)!==JSON.stringify(results)||
    results.length>32||!results.every(sha)||results.some((v,i)=>i>0&&v<=results[i-1])||
    !((decision==="completed"&&reason==="review_finished"&&results.length>0)||
      (decision==="cancelled"&&results.length===0&&["intervention_cancelled","data_unavailable","protocol_error"].includes(reason)))||
    !sha(data.decision_sha256)||(expected!==undefined&&data.decision_sha256!==expected)||
    data.artifact_name!==`decision-${protocol}.json`||data.recorded!==recorded||
    typeof data.created!=="boolean"||(!recorded&&data.created)||
    data.automatic_actions_authorized!==false||data.trusted_timestamp!==false||
    meta.request_count!==0||meta.complete!==false)return null;
  return {digest:data.decision_sha256,recorded,created:data.created};
}
