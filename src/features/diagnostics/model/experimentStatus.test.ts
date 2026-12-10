import { describe,expect,it } from "vitest";
import { parseExperimentStatus } from "./experimentStatus";
import registered from "./experiment-status-registered.fixture.json";
import evaluated from "./experiment-status-evaluated.fixture.json";
import completed from "./experiment-status-completed.fixture.json";
const sha=registered.data.protocol_sha256;
const parse=(data:unknown=completed.data,truncated:unknown=true)=>parseExperimentStatus(data,sha,truncated);
describe("experiment status from actual CLI responses",()=>{
  it("preserves registered, evaluated and completed with all outcomes",()=>{
    expect(parse(registered.data,true)?.state).toBe("registered");
    expect(parse(evaluated.data,false)?.results.length).toBe(1);
    const status=parse();
    expect(status?.state).toBe("multiple_results");
    expect(status?.terminal?.decision).toBe("completed");
    expect(status?.results.map(r=>r.verdict)).toEqual(["observed_gain_above_mde","inconclusive"]);
    expect(status?.results[1].reasons).toContain("confounders_not_cleared");
  });
  it("refuses protocol drift, missing evaluations and inconsistent decisions",()=>{
    expect(parse({...completed.data,protocol_sha256:"0".repeat(64)})).toBeNull();
    expect(parse({...completed.data,selected_result_sha256:completed.data.results[0].result_sha256})).toBeNull();
    expect(parse({...completed.data,automatic_actions_authorized:true})).toBeNull();
    expect(parse({...completed.data,results:completed.data.results.slice(0,1)})).toBeNull();
    expect(parse({...completed.data,terminal:{...completed.data.terminal,result_sha256s:[]}})).toBeNull();
    expect(parse({...completed.data,terminal:{...completed.data.terminal,decision:"cancelled"}})).toBeNull();
    expect(parse({...completed.data,results:completed.data.results.map(r=>({...r,counts:{...r.counts,observed_pairs:99}}))})).toBeNull();
    expect(parse(completed.data,false)).toBeNull();
  });
});

import { parseExperimentDecision } from "./experimentStatus";
import completedPreview from "./experiment-decision-completed-preview.fixture.json";
import completedRecorded from "./experiment-decision-completed-recorded.fixture.json";
import cancelledPreview from "./experiment-decision-cancelled-preview.fixture.json";
import cancelledRecorded from "./experiment-decision-cancelled-recorded.fixture.json";

describe("actual CLI terminal decision receipts",()=>{
  it("binds preview and recorded decisions to protocol, reason and all result digests",()=>{
    for(const [preview,recorded,decision,reason] of [
      [completedPreview,completedRecorded,"completed","review_finished"],
      [cancelledPreview,cancelledRecorded,"cancelled","data_unavailable"],
    ] as const){
      const d=preview.data,results=d.result_sha256s;
      const p=parseExperimentDecision(d,preview.meta,d.protocol_sha256,decision,reason,results,false);
      expect(p?.recorded).toBe(false);
      expect(p?.created).toBe(false);
      const r=parseExperimentDecision(recorded.data,recorded.meta,d.protocol_sha256,decision,reason,results,true,p?.digest);
      expect(r?.recorded).toBe(true);
      expect(r?.created).toBe(true);
      expect(r?.digest).toBe(p?.digest);
    }
  });
  it("rejects stale inventory, digest drift and execution authority",()=>{
    const d=completedPreview.data,m=completedPreview.meta,results=d.result_sha256s;
    const parse=(data:unknown=d,meta:unknown=m)=>parseExperimentDecision(data,meta,d.protocol_sha256,"completed","review_finished",results,false);
    expect(parse({...d,result_sha256s:results.slice(0,1)})).toBeNull();
    expect(parse({...d,result_sha256s:[...results].reverse()})).toBeNull();
    expect(parse({...d,automatic_actions_authorized:true})).toBeNull();
    expect(parse({...d,trusted_timestamp:true})).toBeNull();
    expect(parse({...d,created:true})).toBeNull();
    expect(parse({...d,recorded:true})).toBeNull();
    expect(parse({...d,artifact_name:"other.json"})).toBeNull();
    expect(parse({...d,reason:"protocol_error"})).toBeNull();
    expect(parse(d,{...m,request_count:1})).toBeNull();
    expect(parseExperimentDecision(completedRecorded.data,completedRecorded.meta,d.protocol_sha256,"completed","review_finished",results,true,"0".repeat(64))).toBeNull();
  });
});
