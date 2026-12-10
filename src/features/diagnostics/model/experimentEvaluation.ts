const object=(v:unknown):v is Record<string,unknown>=>typeof v==="object"&&v!==null&&!Array.isArray(v);
const sha=(v:unknown):v is string=>typeof v==="string"&&/^[a-f0-9]{64}$/.test(v);
const count=(v:unknown):v is number=>typeof v==="number"&&Number.isSafeInteger(v)&&v>=0&&v<=200;
const number=(v:unknown):v is number=>typeof v==="number"&&Number.isFinite(v);
const nullable=(v:unknown):v is number|null=>v===null||number(v);
const interval=(v:unknown):v is [number,number]|null=>v===null||(Array.isArray(v)&&v.length===2&&v.every(number)&&v[0]<=v[1]);
export const CONFOUNDERS=["concurrent_release","algorithm_change","tracking_change","cohort_interference"] as const;
export const ATTESTATIONS=["unknown","clear","present"] as const;
export type Attestation=(typeof ATTESTATIONS)[number];
export function parseEvaluation(data:unknown,meta:unknown,protocol:string,collections:string[],confounders:Attestation[],write:boolean,expected?:string){
  if(!sha(protocol)||collections.length!==3||!collections.every(sha)||new Set(collections).size!==3||
    confounders.length!==4||!confounders.every(v=>ATTESTATIONS.includes(v))||
    !object(data)||!object(meta)||data.profile!=="paired_seo_experiment_v1"||data.protocol_sha256!==protocol||
    !sha(data.dataset_id)||data.metric!=="clicks_per_page_day"||typeof data.hypothesis!=="string"||data.hypothesis.length>2000||
    !number(data.mde)||data.mde<=0||!number(data.max_pretrend)||data.max_pretrend<=0||
    data.technical_fix_verified!==false||data.automatic_actions_authorized!==false||
    meta.complete!==false||meta.request_count!==0||meta.strict!==true||typeof meta.truncated!=="boolean"||
    !object(data.confounders)||Object.keys(data.confounders).length!==4)return null;
  const c=data.confounders;
  if(CONFOUNDERS.some((k,i)=>c[k]!==confounders[i]))return null;
  if(!Array.isArray(data.windows)||data.windows.length!==3||
    !data.windows.every((w,i)=>object(w)&&w.collection_id===collections[i]&&typeof w.start==="string"&&
      /^\d{4}-\d{2}-\d{2}$/.test(w.start)&&typeof w.end==="string"&&/^\d{4}-\d{2}-\d{2}$/.test(w.end)&&
      ["provider_limited","truncated"].includes(String(w.coverage))&&typeof w.fetched_at==="string"))return null;
  if(!object(data.counts))return null;
  const {declared_pairs:d,observed_pairs:o,missing_pairs:m,low_baseline_pairs:l}=data.counts;
  if(!count(d)||d===0||!count(o)||!count(m)||!count(l)||o+m+l!==d||
    !Array.isArray(data.pairs)||data.pairs.length!==d||
    !Array.isArray(data.limitations_reasons)||!data.limitations_reasons.every(r=>typeof r==="string"&&r.length>0&&r.length<=128)||
    !nullable(data.effect_mean)||!nullable(data.pretrend_mean)||!nullable(data.effect_pair_sd)||
    !interval(data.effect_bootstrap95)||!interval(data.pretrend_bootstrap95)||typeof data.pretrend_equivalence_screen!=="boolean"||
    typeof data.verdict!=="string"||!["inconclusive","observed_gain_above_mde","observed_gain_below_mde"].includes(data.verdict)||
    meta.truncated!==(data.verdict==="inconclusive")||meta.truncated!==(data.limitations_reasons.length>0))return null;
  const pairs=data.pairs;
  const unique=new Set<string>();
  const states={observed:0,unknown:0,low_baseline_volume:0};
  for(const row of pairs){
    if(!object(row)||typeof row.treatment!=="string"||typeof row.control!=="string"||row.treatment===row.control||
      unique.has(row.treatment)||unique.has(row.control))return null;
    unique.add(row.treatment);unique.add(row.control);
    if(row.state==="observed"){
      if(!number(row.post_did)||!number(row.pretrend_did)||
        !Array.isArray(row.treatment_clicks_per_day)||row.treatment_clicks_per_day.length!==3||!row.treatment_clicks_per_day.every(number)||
        !Array.isArray(row.control_clicks_per_day)||row.control_clicks_per_day.length!==3||!row.control_clicks_per_day.every(number))return null;
      states.observed++;
    }else if(row.state==="unknown"||row.state==="low_baseline_volume")states[row.state]++;
    else return null;
  }
  if(states.observed!==o||states.unknown!==m||states.low_baseline_volume!==l)return null;
  if(data.verdict!=="inconclusive"&&(!data.effect_bootstrap95||!data.pretrend_equivalence_screen||
    confounders.some(v=>v!=="clear")||o<20||m!==0||l!==0||
    (data.verdict==="observed_gain_above_mde"?data.effect_bootstrap95[0]<data.mde:data.effect_bootstrap95[1]>=data.mde)))return null;
  const receipt=write?data.archive_receipt:data.archive_preview;
  if((write?data.archive_preview:data.archive_receipt)!==undefined||!object(receipt)||
    receipt.profile!==(write?"local_experiment_result_archive_v1":"local_experiment_result_archive_preview_v1")||
    receipt.protocol_sha256!==protocol||!sha(receipt.result_sha256)||
    receipt.artifact_name!==`result-${protocol}-${receipt.result_sha256}.json`||
    receipt.trusted_preregistration_timestamp!==false||typeof receipt.created!=="boolean"||
    (!write&&receipt.created)||(write&&(!sha(expected)||receipt.result_sha256!==expected)))return null;
  return {digest:receipt.result_sha256,created:receipt.created,verdict:data.verdict,declared:d,observed:o,missing:m,low:l,
    effect:data.effect_mean,ci:data.effect_bootstrap95,pretrend:data.pretrend_mean,pretrendCi:data.pretrend_bootstrap95,
    reasons:data.limitations_reasons as string[],mde:data.mde,windows:data.windows.map(w=>({start:w.start as string,end:w.end as string,coverage:w.coverage as string})),
    hypothesis:data.hypothesis};
}
