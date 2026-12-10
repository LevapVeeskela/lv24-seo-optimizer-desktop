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
