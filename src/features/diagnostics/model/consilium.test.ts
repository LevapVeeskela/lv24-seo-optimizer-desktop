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
