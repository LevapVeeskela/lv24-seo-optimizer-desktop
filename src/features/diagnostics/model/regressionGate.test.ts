import {describe,expect,it} from "vitest";
import failed from "../../../../contracts/cli-v1/geo-regression-failed.json";
import passed from "../../../../contracts/cli-v1/geo-regression-passed.json";
import unknown from "../../../../contracts/cli-v1/geo-regression-unknown.json";
import schemaFailed from "../../../../contracts/cli-v1/geo-schema-regression-failed.json";
import schemaUnknown from "../../../../contracts/cli-v1/geo-schema-regression-unknown.json";
import {parseRegression} from "./regressionGate";
describe("static regression gate",()=>{
  it("preserves gate states and codes including nonzero successful envelopes",()=>{
    expect(parseRegression(passed.data,passed.meta,false)?.exit).toBe(0);
    expect(parseRegression(failed.data,failed.meta,false)?.exit).toBe(6);
    expect(parseRegression(unknown.data,unknown.meta,false)).toMatchObject({state:"unknown",rows:null,exit:5});
    expect(parseRegression(failed.data,failed.meta,false)?.rows?.filter(r=>r.blocking).map(r=>r.key)).toEqual(failed.data.blocking_rules);
  });
  it("distinguishes literal JSON-LD declaration loss from unknown evidence",()=>{
    expect(parseRegression(schemaFailed.data,schemaFailed.meta,true)?.rows?.find(r=>r.key==="Organization")).toMatchObject({before:1,after:0,blocking:true});
    expect(parseRegression(schemaUnknown.data,schemaUnknown.meta,true)).toMatchObject({state:"unknown",rows:null,exit:5});
  });
  it("rejects inconsistent states, exit codes, blocking lists and profiles",()=>{
    expect(parseRegression(failed.data,{...failed.meta,gate_exit_code:0},false)).toBeNull();
    expect(parseRegression({...failed.data,blocking_rules:[]},failed.meta,false)).toBeNull();
    expect(parseRegression({...unknown.data,changes:[]},unknown.meta,false)).toBeNull();
    expect(parseRegression(failed.data,failed.meta,true)).toBeNull();
    expect(parseRegression({...schemaFailed.data,changes:schemaFailed.data.changes.map(r=>({...r,declaration_loss:false}))},schemaFailed.meta,true)).toBeNull();
  });
});
