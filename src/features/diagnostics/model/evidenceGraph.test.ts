import { describe, expect, it } from "vitest";
import { graphUrl, parseEvidenceGraph } from "./evidenceGraph";
import normal from "./evidence-graph-normal.fixture.json";
import partial from "./evidence-graph-partial.fixture.json";

const request = { previousRun: 1, currentRun: 2, url: "https://example.com/a", graphDepth: 1 };
const parse = (data: unknown = normal.data) => parseEvidenceGraph(data, request);
describe("typed evidence graph actual backend contract", () => {
  it("preserves node identity, directions and provenance from the actual CLI", () => {
    const graph = parse();
    expect(graph?.nodes.length).toBe(14);
    expect(graph?.edges.length).toBe(30);
    expect(graph?.nodes.find(n=>n.id===graph.root)?.label).toBe(request.url);
    expect(graph?.typeCounts.resolution_receipt).toBe(1);
    expect(graph?.edges.some(e=>e.type==="recorded_issue_resolution" && e.provenance==="historical_local_receipt")).toBe(true);
    expect(graph?.edges.some(e=>e.type==="rule_observation" && e.provenance==="stored_crawl_observation")).toBe(true);
    expect(graph?.edges.some(e=>e.type==="shares_local_task_identity" && e.provenance==="current_local_state")).toBe(true);
  });
  it("keeps partial evidence and unobserved page/run pairs", () => {
    const graph = parseEvidenceGraph(partial.data,{...request,graphDepth:2});
    expect(partial.meta.truncated).toBe(true);
    expect(graph?.counts.unobserved_page_run_pairs).toBe(2);
    expect(graph?.nodes.length).toBe(14);
    expect(graph?.edges.length).toBe(26);
  });
  it("rejects altered request identity, dangling or mistyped edges and duplicate IDs", () => {
    expect(parseEvidenceGraph(normal.data,{...request,currentRun:3})).toBeNull();
    expect(parseEvidenceGraph(normal.data,{...request,url:"https://example.com/b"})).toBeNull();
    expect(parse({...normal.data,root:normal.data.nodes[0].id})).toBeNull();
    expect(parse({...normal.data,site_wide_complete:true})).toBeNull();
    expect(parse({...normal.data,nodes:normal.data.nodes.map(n=>n.type==="crawl_run"?{...n,run_id:{toString:0}}:n)})).toBeNull();
    expect(parse({...normal.data,counts:{...normal.data.counts,nodes:15}})).toBeNull();
    expect(parse({...normal.data,nodes:[...normal.data.nodes.slice(1),normal.data.nodes[1]]})).toBeNull();
    expect(parse({...normal.data,edges:[...normal.data.edges.slice(1),normal.data.edges[1]]})).toBeNull();
    expect(parse({...normal.data,edges:normal.data.edges.map((e,i)=>i===0?{...e,target:"page:"+"0".repeat(64)}:e)})).toBeNull();
    expect(parse({...normal.data,edges:normal.data.edges.map((e,i)=>i===0?{...e,source_kind:"historical_local_receipt"}:e)})).toBeNull();
    expect(parse({...normal.data,edges:normal.data.edges.map((e,i)=>i===0?{...e,type:"unknown"}:e)})).toBeNull();
  });
  it("normalizes explicit URL identity without changing path or query", () => {
    expect(graphUrl("https://EXAMPLE.com:443/a/../b?x=1")).toBe("https://example.com/a/../b?x=1");
    expect(graphUrl("https://example.com")).toBe("https://example.com/");
    for(const u of ["file:///tmp/x","https://u:p@example.com/","https://example.com/#fragment","https://example.com/a b","--allow-write"]) expect(graphUrl(u)).toBeNull();
  });
});
