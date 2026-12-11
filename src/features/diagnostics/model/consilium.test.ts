import {describe,expect,it} from "vitest";
import {parseActionCatalogue} from "./actionCatalogue";
import {parseConsilium,validLocalAgents} from "./consilium";
import agree from "./consilium-agree.fixture.json";
import disagree from "./consilium-disagree.fixture.json";
import gap from "./consilium-gap.fixture.json";

const models={plannerModel:"planner",reviewerModel:"reviewer",plannerPort:1234,reviewerPort:8080};
const request={previousRun:1,currentRun:2,url:"https://example.com/a",graphDepth:1};
async function catalogue(){
  const c=await parseActionCatalogue(agree.catalogue.data,agree.graph.data,agree.graph.meta.truncated,request);
  if(!c)throw Error("actual CLI catalogue refused");
  return c;
}
describe("snapshot-bound local consilium actual CLI with mocked transport",()=>{
  it("preserves consensus, disagreement and priority gap",async()=>{
    const c=await catalogue();
    for(const [fixture,status,common,disputed,gaps] of [[agree,"validated",1,0,0],[disagree,"no_consensus",0,2,0],[gap,"priority_gap",1,0,1]] as const){
      const p=await parseConsilium(fixture.review.data,fixture.review.meta,c,models);
      expect(p?.status).toBe(status);
      expect(p?.common.length).toBe(common);
      expect(p?.disputed.length).toBe(disputed);
      expect(p?.gap.length).toBe(gaps);
      expect(p?.total.total_tokens).toBe(520);
    }
  });
  it("rejects stale snapshot, cloud identity, token mismatch and forged agreement",async()=>{
    const c=await catalogue(),data=agree.review.data,meta=agree.review.meta;
    const parse=(d:unknown,m:unknown=meta)=>parseConsilium(d,m,c,models);
    expect(await parse({...data,graph_sha256:"0".repeat(64)})).toBeNull();
    expect(await parse({...data,execution_authorized:true})).toBeNull();
    expect(await parse({...data,review_context_sha256:"0".repeat(64)})).toBeNull();
    expect(await parse({...data,agent_review:{...data.agent_review,agents:data.agent_review.agents.map(a=>({...a,provider:"openai"}))}})).toBeNull();
    expect(await parse({...data,agent_review:{...data.agent_review,total_usage:{...data.agent_review.total_usage,total_tokens:999}}})).toBeNull();
    expect(await parse({...data,selected_actions:[]})).toBeNull();
    expect(await parse({...data,agent_review:{...data.agent_review,status:"no_consensus"}})).toBeNull();
    expect(await parse(data,{...meta,truncated:true})).toBeNull();
    expect(await parseConsilium(data,meta,c,{...models,plannerModel:"other"})).toBeNull();
  });
  it("allows explicit distinct local aliases and rejects injection and invalid ports",()=>{
    expect(validLocalAgents(models)).toBe(true);
    for(const m of [{...models,plannerModel:"--allow-cloud-review"},{...models,plannerModel:"reviewer"},{...models,reviewerPort:0},{...models,reviewerPort:65536}])
      expect(validLocalAgents(m)).toBe(false);
  });
});

import mixed from "./consilium-mixed.fixture.json";
import cloud from "./consilium-cloud.fixture.json";
import {validReviewAgents} from "./consilium";
describe("actual CLI cloud and mixed consilium (mock transport only)",()=>{
  it("binds each selected provider and reported cloud call count",async()=>{
    for(const [f,plannerProvider,reviewerProvider] of [[mixed,"local","mistral"],[cloud,"openai","groq"]] as const){
      const c=await parseActionCatalogue(f.catalogue.data,f.graph.data,f.graph.meta.truncated,request);
      expect(c).not.toBeNull();
      if(!c)throw Error("catalogue rejected");
      const options={...models,plannerProvider,reviewerProvider,reviewerPort:1234};
      const p=await parseConsilium(f.review.data,f.review.meta,c,options);
      expect(p?.status).toBe("validated");
      expect(p?.agents.map(a=>a.provider)).toEqual([plannerProvider,reviewerProvider]);
      expect(p?.total.total_tokens).toBe(220);
      expect(await parseConsilium(f.review.data,f.review.meta,c,{...options,reviewerProvider:"local"})).toBeNull();
      expect(await parseConsilium({...f.review.data,agent_review:{...f.review.data.agent_review,cloud_model_calls:0}},f.review.meta,c,options)).toBeNull();
    }
  });
  it("permits distinct provider/model identities, not arbitrary providers or cloud port overrides",()=>{
    expect(validReviewAgents({...models,plannerProvider:"openai",reviewerProvider:"groq",reviewerModel:"planner",reviewerPort:1234})).toBe(true);
    expect(validReviewAgents({...models,reviewerProvider:"mistral"})).toBe(false);
    expect(validReviewAgents({...models,plannerProvider:"openai",reviewerProvider:"openai",reviewerModel:"planner",reviewerPort:1234})).toBe(false);
  });
});

import tierComplete from "./consilium-top-tier-complete.fixture.json";
import tierMissing from "./consilium-top-tier-missing.fixture.json";
import tierAbstain from "./consilium-top-tier-abstain.fixture.json";
describe("strict top-tier coverage from actual CLI",()=>{
  it("distinguishes complete, missing same-tier coverage and abstention",async()=>{
    for(const [f,status,missing,gap] of [[tierComplete,"validated",0,0],[tierMissing,"priority_gap",1,1],[tierAbstain,"no_consensus",2,0]] as const){
      const c=await parseActionCatalogue(f.catalogue.data,f.graph.data,f.graph.meta.truncated,request);
      if(!c)throw Error("catalogue rejected");
      const options={...models,requireTopTier:true};
      const result=await parseConsilium(f.review.data,f.review.meta,c,options);
      expect(result?.status).toBe(status);
      expect(result?.coverage?.required.length).toBe(2);
      expect(result?.coverage?.missing.length).toBe(missing);
      expect(result?.gap.length).toBe(gap);
      expect(await parseConsilium(f.review.data,f.review.meta,c,models)).toBeNull();
      const d=f.review.data;
      expect(await parseConsilium({...d,agent_review:{...d.agent_review,priority_coverage:{...d.agent_review.priority_coverage,missing_action_ids:["0".repeat(64)]}}},f.review.meta,c,options)).toBeNull();
    }
  });
  it("rejects old-profile responses when strict coverage was requested",async()=>{
    const c=await catalogue();
    expect(await parseConsilium(agree.review.data,agree.review.meta,c,{...models,requireTopTier:true})).toBeNull();
  });
});

import {parseReviewAttempts} from "./consilium";
describe("bounded model attempt accounting",()=>{
  const mixed={...models,reviewerProvider:"groq" as const,reviewerPort:1234};
  const raw={model_http_attempts_started:2,cloud_http_attempts_started:1,validated_model_responses:1,
    cloud_billing_possible:true,all_started_responses_validated:false,
    validated_reported_usage:{prompt_tokens:30,completion_tokens:5,total_tokens:35}};
  it("validates the ordered prefix and reported token bounds",()=>{
    expect(parseReviewAttempts(raw,mixed)).toEqual({started:2,cloud:1,validated:1,possible:true,allValidated:false,totals:raw.validated_reported_usage});
    const first={...raw,model_http_attempts_started:1,cloud_http_attempts_started:0,cloud_billing_possible:false,all_started_responses_validated:true};
    expect(parseReviewAttempts(first,mixed)?.possible).toBe(false);
    const none={...first,model_http_attempts_started:0,validated_model_responses:0,validated_reported_usage:{prompt_tokens:0,completion_tokens:0,total_tokens:0}};
    expect(parseReviewAttempts(none,mixed)?.started).toBe(0);
  });
  it("rejects forged, inconsistent or missing accounting",()=>{
    for(const v of [undefined,null,{...raw,model_http_attempts_started:3},{...raw,model_http_attempts_started:1},
      {...raw,cloud_http_attempts_started:0},{...raw,validated_model_responses:3},{...raw,cloud_billing_possible:false},
      {...raw,all_started_responses_validated:true},{...raw,validated_reported_usage:{prompt_tokens:4097,completion_tokens:1,total_tokens:4098}},
      {...raw,validated_reported_usage:{...raw.validated_reported_usage,total_tokens:36}},{...raw,credential:"never render"}])
      expect(parseReviewAttempts(v,mixed)).toBeNull();
  });
});
