import { describe, expect, it } from "vitest";
import { parseActionCatalogue } from "./actionCatalogue";
import normal from "./action-catalogue-normal.fixture.json";
import partial from "./action-catalogue-partial.fixture.json";

const request = {previousRun:1,currentRun:2,url:"https://example.com/a",graphDepth:1};
const parse = (data:unknown=normal.plan.data, graph:unknown=normal.graph.data, truncated:unknown=false) =>
  parseActionCatalogue(data,graph,truncated,request);

describe("deterministic action catalogue from actual CLI snapshots", () => {
  it("binds exact graph, catalogue and action digests, including edges", async () => {
    const plan = await parse();
    expect(plan?.candidates.map(c=>c.kind)).toEqual(["review_observed_failure","review_resolution_candidate"]);
    expect(plan?.omitted).toBe(0);
    expect(plan?.graphSha).toBe(normal.plan.data.graph_sha256);
    expect(plan?.catalogueSha).toBe(normal.plan.data.catalogue_sha256);
    expect(plan?.candidates.every(c=>c.evidence.length>0)).toBe(true);
  });
  it("preserves partial evidence", async () => {
    const p = await parseActionCatalogue(partial.plan.data,partial.graph.data,partial.graph.meta.truncated,{...request,graphDepth:2});
    expect(partial.plan.meta.truncated).toBe(true);
    expect(p?.candidates.length).toBe(3);
    expect(p?.candidates.some(c=>c.kind==="collect_missing_evidence")).toBe(true);
    expect(await parse(partial.plan.data)).toBeNull();
  });
  it("rejects altered graph, catalogue, execution flags and selection", async () => {
    expect(await parse(normal.plan.data,{...normal.graph.data,origin:"https://else.invalid"})).toBeNull();
    expect(await parse(normal.plan.data,normal.graph.data,true)).toBeNull();
    expect(await parse({...normal.plan.data,catalogue_sha256:"0".repeat(64)})).toBeNull();
    expect(await parse({...normal.plan.data,execution_authorized:true})).toBeNull();
    expect(await parse({...normal.plan.data,selected_actions:[]})).toBeNull();
    expect(await parse({...normal.plan.data,budget:{...normal.plan.data.budget,model_calls:1}})).toBeNull();
    expect(await parse({...normal.plan.data,candidates:normal.plan.data.candidates.map(c=>({...c,human_review_required:false}))})).toBeNull();
    expect(await parse({...normal.plan.data,candidates:normal.plan.data.candidates.map(c=>({...c,evidence_edge_ids:[]}))})).toBeNull();
  });
});
