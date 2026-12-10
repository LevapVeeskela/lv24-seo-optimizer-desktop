import {describe,expect,it} from "vitest";
import {parseKnowledge,parseAnnReceipt} from "./knowledgeSearch";
import lexical from "./knowledge-lexical.fixture.json";
import cosine from "./knowledge-cosine.fixture.json";
import hybrid from "./knowledge-hybrid.fixture.json";
import ann from "./knowledge-ann.fixture.json";
describe("actual CLI knowledge snapshots",()=>{
  it("preserves lexical, cosine, hybrid and ANN scopes",()=>{
    for(const [fixture,mode,n] of [[lexical,"lexical",5],[cosine,"cosine",10],[hybrid,"hybrid",10],[ann,"ann",10]] as const){
      const p=parseKnowledge(fixture.data,fixture.meta,fixture.data.manifest_sha256,mode,"mock");
      expect(p?.hits.length).toBe(n);
      expect(p?.nodes).toBe(25);
      expect(p?.graphs.length).toBe(2);
      expect(p?.approximate).toBe(false);
      expect(p?.requests).toBe(mode==="lexical"?0:1);
    }
    const p=parseKnowledge(lexical.data,lexical.meta,lexical.data.manifest_sha256,"lexical","");
    expect(new Set(p?.hits.map(h=>h.id)).size).toBeLessThan(5);
    expect(new Set(p?.hits.map(h=>h.key)).size).toBe(5);
  });
  it("rejects mismatched snapshots, mode, evidence and authorization",()=>{
    const d=ann.data,m=ann.meta,sha=d.manifest_sha256;
    const parse=(data:unknown=d,meta:unknown=m)=>parseKnowledge(data,meta,sha,"ann","mock");
    expect(parse({...d,execution_authorized:true})).toBeNull();
    expect(parse({...d,manifest_sha256:"0".repeat(64)})).toBeNull();
    expect(parse({...d,ann:{...d.ann,approximate:true}})).toBeNull();
    expect(parse({...d,embedding_model:"other"})).toBeNull();
    expect(parse({...d,hits:d.hits.map(h=>({...h,graph_sha256:"0".repeat(64)}))})).toBeNull();
    expect(parse({...d,hits:d.hits.map(h=>({...h,edges:h.edges.map(e=>({...e,source_kind:"unknown"}))}))})).toBeNull();
    expect(parse(d,{...m,truncated:false})).toBeNull();
    expect(parseKnowledge(d,m,sha,"cosine","mock")).toBeNull();
  });
});

import preview from "./knowledge-ann-preview.fixture.json";
import created from "./knowledge-ann-created.fixture.json";
import persistent from "./knowledge-ann-persistent.fixture.json";

describe("actual persistent ANN CLI receipts",()=>{
  const manifest=preview.data.manifest_sha256;
  const digest=preview.data.artifact_sha256;
  it("validates preview, creation and matching persisted search",()=>{
    expect(parseAnnReceipt(preview.data,preview.meta,manifest,"mock",false)?.sha).toBe(digest);
    expect(parseAnnReceipt(created.data,created.meta,manifest,"mock",true,digest)?.created).toBe(true);
    expect(parseKnowledge(persistent.data,persistent.meta,manifest,"ann","mock",digest)?.hits).toHaveLength(10);
    expect(parseKnowledge(persistent.data,persistent.meta,manifest,"ann","mock")).toBeNull();
    expect(parseKnowledge(ann.data,ann.meta,ann.data.manifest_sha256,"ann","mock",digest)).toBeNull();
  });
  it("rejects wrong identity, phase, bounds and authorization",()=>{
    const parse=(data:unknown=preview.data,meta:unknown=preview.meta)=>parseAnnReceipt(data,meta,manifest,"mock",false);
    for(const patch of [{created:true},{model:"wrong"},{manifest_sha256:"0".repeat(64)},{artifact_bytes:3000001},{dimensions:1025},{node_count:0},{model_promotion_authorized:true}]){
      expect(parse({...preview.data,...patch})).toBeNull();
    }
    expect(parse(preview.data,{...preview.meta,request_count:1})).toBeNull();
    expect(parseAnnReceipt(created.data,created.meta,manifest,"mock",true,"0".repeat(64))).toBeNull();
    expect(parseKnowledge(persistent.data,persistent.meta,manifest,"ann","mock","0".repeat(64))).toBeNull();
  });
});
