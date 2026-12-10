import {describe,it,expect} from "vitest";
import {buildProtocolDraft,draftIdentity,matchesDraftReceipt,validDraftStart,type DraftFields} from "./experimentDraft";
const fields:DraftFields={hypothesis:"Improve snippet",dataset:"a".repeat(64),start:"2026-12-14",days:7,mde:"2",pretrend:"0.5",pairs:"https://example.com/t\thttps://example.com/c"};
describe("fixed protocol draft",()=>{
  it("serializes exact UTF-8 bytes and binds filename and receipt",async()=>{
    const content=buildProtocolDraft(fields);
    expect(content).not.toBeNull();
    if(!content)throw Error("draft refused");
    expect(JSON.parse(content)).toEqual({version:1,hypothesis:fields.hypothesis,dataset_id:fields.dataset,pre1_start:fields.start,window_days:7,metric:"clicks_per_page_day",direction:"increase",mde:2,max_pretrend:0.5,pairs:[{treatment:"https://example.com/t",control:"https://example.com/c"}],stopping_rule:"fixed_three_windows_no_early_stop"});
    const id=await draftIdentity(content);
    expect(id.sha256).toMatch(/^[a-f0-9]{64}$/);
    expect(id.name).toBe("draft-"+id.sha256+".json");
    expect(matchesDraftReceipt(id,id)).toBe(true);
    expect(matchesDraftReceipt({...id,bytes:id.bytes+1},id)).toBe(false);
    expect(matchesDraftReceipt({...id,name:"protocol.json"},id)).toBe(false);
    expect((await draftIdentity(content+" ")).sha256).not.toBe(id.sha256);
  });
  it("accepts only exact locale-independent Gregorian dates",()=>{
    for(const date of ["2024-02-29","2000-02-29","0001-01-01","9999-12-31"])expect(validDraftStart(date)).toBe(true);
    for(const date of ["2026-02-29","1900-02-29","2026-04-31","2026-13-01","0000-01-01","2026-1-01","01/10/2026","2026-10-01 ",""])expect(validDraftStart(date)).toBe(false);
  });
  it("rejects invalid dates, thresholds, duplicate and foreign pairs",()=>{
    for(const patch of [{start:"2026-02-30"},{days:8},{mde:"0"},{pretrend:"3"},{mde:"Infinity"},{dataset:"invalid"},{hypothesis:" "},{pairs:"https://example.com/t https://example.com/c"},{pairs:"https://example.com/t\thttps://example.com/t"},{pairs:"https://example.com/t\thttps://other.example/c"},{pairs:"https://user:pass@example.com/t\thttps://example.com/c"},{pairs:"https://example.com/t#anchor\thttps://example.com/c"}]){
      expect(buildProtocolDraft({...fields,...patch})).toBeNull();
    }
  });
});
