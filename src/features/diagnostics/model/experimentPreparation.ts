const record=(v:unknown):v is Record<string,unknown>=>typeof v==="object"&&v!==null&&!Array.isArray(v);
const sha=(v:unknown):v is string=>typeof v==="string"&&/^[a-f0-9]{64}$/.test(v);
const count=(v:unknown,min:number,max:number):v is number=>typeof v==="number"&&Number.isSafeInteger(v)&&v>=min&&v<=max;
const finite=(v:unknown,min:number,max:number):v is number=>typeof v==="number"&&Number.isFinite(v)&&v>=min&&v<=max;
export interface PowerAssumptions {assumedEffect:number;pairSd:number;targetPower:number;designEffect:number}
export function validPower(a:PowerAssumptions){
  return finite(a.assumedEffect,-1000000,1000000)&&finite(a.pairSd,0.000001,1000000)&&finite(a.targetPower,0.5,0.999)&&finite(a.designEffect,1,1000);
}
export function parseRegistration(data:unknown,meta:unknown,protocol:string,write:boolean){
  if(!sha(protocol)||!record(data)||!record(meta)||data.profile!=="local_experiment_protocol_archive_v1"||
    data.protocol_sha256!==protocol||data.artifact_name!==`protocol-${protocol}.json`||!sha(data.dataset_id)||
    !count(data.declared_pairs,1,200)||typeof data.registered!=="boolean"||typeof data.created!=="boolean"||
    (!write&&data.created)||(write&&!data.registered)||(data.created&&!data.registered)||
    data.trusted_preregistration_timestamp!==false||data.automatic_actions_authorized!==false||
    meta.total!==data.declared_pairs||meta.request_count!==0)return null;
  return {registered:data.registered,created:data.created,pairs:data.declared_pairs,dataset:data.dataset_id};
}
const reasons=new Set(["assumed_effect_not_above_practical_threshold","required_pairs_exceed_reporting_bound","required_pairs_exceed_protocol_limit","declared_pairs_below_evaluation_minimum","declared_pairs_below_target_nominal_power","nominal_interval_too_wide"]);
export function parsePowerPlan(data:unknown,meta:unknown,protocol:string,a:PowerAssumptions){
  if(!validPower(a)||!sha(protocol)||!record(data)||!record(meta)||data.profile!=="paired_normal_power_plan_v1"||
    data.protocol_sha256!==protocol||!sha(data.dataset_id)||data.metric!=="clicks_per_page_day"||
    !count(data.declared_pairs,1,200)||!finite(data.practical_mde,Number.MIN_VALUE,1000000)||
    data.assumed_effect!==a.assumedEffect||data.assumed_pair_sd!==a.pairSd||data.target_power!==a.targetPower||
    data.assumed_design_effect!==a.designEffect||!finite(data.nominal_power,0,1)||
    !finite(data.nominal_half_width,0,Number.MAX_VALUE)||data.maximum_protocol_pairs!==200||data.reporting_cap!==1000000000||
    data.automatic_actions_authorized!==false||!Array.isArray(data.limitations_reasons)||
    !data.limitations_reasons.every(v=>typeof v==="string"&&reasons.has(v))||
    new Set(data.limitations_reasons).size!==data.limitations_reasons.length||
    data.planning_screen_pass!==(data.limitations_reasons.length===0)||
    meta.truncated!==(data.limitations_reasons.length>0)||meta.total!==data.declared_pairs||meta.request_count!==0)return null;
  const p=data.required_pairs_for_power,w=data.required_pairs_for_width,n=data.required_pairs;
  if((p!==null&&!count(p,1,1000000000))||(w!==null&&!count(w,1,1000000000))||
    (n!==null&&!count(n,20,1000000000))||n!==(p===null||w===null?null:Math.max(20,p,w)))return null;
  return {declared:data.declared_pairs,mde:data.practical_mde,power:data.nominal_power,halfWidth:data.nominal_half_width,required:n,pass:data.planning_screen_pass,reasons:data.limitations_reasons as string[]};
}
