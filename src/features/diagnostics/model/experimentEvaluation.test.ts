import {describe,it,expect} from "vitest";
import {parseEvaluation,type Attestation} from "./experimentEvaluation";
import complete from "./experiment-evaluation-complete-preview.fixture.json";
import archived from "./experiment-evaluation-complete-archived.fixture.json";
import incomplete from "./experiment-evaluation-inconclusive-preview.fixture.json";
import incompleteArchived from "./experiment-evaluation-inconclusive-archived.fixture.json";
const clear:Attestation[]=["clear","clear","clear","clear"];
describe("actual Backend hash-bound evaluation",()=>{
  it("validates both positive and inconclusive preview and archived receipts",()=>{
    for(const [preview,saved] of [[complete,archived],[incomplete,incompleteArchived]]){
      const d=preview.data,ids=d.windows.map(w=>w.collection_id);
      const result=parseEvaluation(d,preview.meta,d.protocol_sha256,ids,clear,false);
      expect(result?.verdict).toBe(d.verdict);
      expect(result?.missing).toBe(d.counts.missing_pairs);
      const receipt=parseEvaluation(saved.data,saved.meta,d.protocol_sha256,ids,clear,true,result?.digest);
      expect(receipt?.created).toBe(true);
      expect(receipt?.digest).toBe(result?.digest);
    }
  });
  it("rejects drift, malformed pair accounting and false execution authority",()=>{
    const d=complete.data,ids=d.windows.map(w=>w.collection_id);
    const parse=(data:unknown=d,meta:unknown=complete.meta)=>parseEvaluation(data,meta,d.protocol_sha256,ids,clear,false);
    expect(parse({...d,windows:[...d.windows].reverse()})).toBeNull();
    expect(parse({...d,technical_fix_verified:true})).toBeNull();
    expect(parse({...d,automatic_actions_authorized:true})).toBeNull();
    expect(parse({...d,confounders:{...d.confounders,tracking_change:"unknown"}})).toBeNull();
    expect(parse({...d,counts:{...d.counts,observed_pairs:19}})).toBeNull();
    expect(parse({...d,pairs:d.pairs.slice(0,19)})).toBeNull();
    expect(parse({...d,archive_preview:{...d.archive_preview,created:true}})).toBeNull();
    expect(parse(d,{...complete.meta,request_count:1})).toBeNull();
    expect(parseEvaluation(archived.data,archived.meta,d.protocol_sha256,ids,clear,true,"0".repeat(64))).toBeNull();
  });
});
