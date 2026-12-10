import {describe,it,expect} from "vitest";
import {parseRegistration,parsePowerPlan,validPower} from "./experimentPreparation";
import preview from "./experiment-register-preview.fixture.json";
import recorded from "./experiment-register-recorded.fixture.json";
import retry from "./experiment-register-retry.fixture.json";
import adequate from "./experiment-power-adequate.fixture.json";
import inadequate from "./experiment-power-inadequate.fixture.json";
describe("actual CLI protocol preparation",()=>{
  it("preserves preview, creation and idempotent retry",()=>{
    const sha=preview.data.protocol_sha256;
    expect(parseRegistration(preview.data,preview.meta,sha,false)?.registered).toBe(false);
    expect(parseRegistration(recorded.data,recorded.meta,sha,true)?.created).toBe(true);
    expect(parseRegistration(retry.data,retry.meta,sha,true)?.created).toBe(false);
    expect(parseRegistration(recorded.data,recorded.meta,sha,false)).toBeNull();
    expect(parseRegistration(preview.data,preview.meta,sha,true)).toBeNull();
    expect(parseRegistration({...recorded.data,automatic_actions_authorized:true},recorded.meta,sha,true)).toBeNull();
    expect(parseRegistration({...recorded.data,trusted_preregistration_timestamp:true},recorded.meta,sha,true)).toBeNull();
    expect(parseRegistration({...recorded.data,artifact_name:"other.json"},recorded.meta,sha,true)).toBeNull();
  });
  it("preserves adequate and inadequate nominal power plans",()=>{
    const a={assumedEffect:10,pairSd:0.1,targetPower:0.8,designEffect:1};
    const b={...a,assumedEffect:0,pairSd:1};
    const sha=adequate.data.protocol_sha256;
    expect(parsePowerPlan(adequate.data,adequate.meta,sha,a)?.required).toBe(20);
    expect(parsePowerPlan(adequate.data,adequate.meta,sha,a)?.pass).toBe(true);
    expect(parsePowerPlan(inadequate.data,inadequate.meta,sha,b)?.required).toBeNull();
    expect(parsePowerPlan(inadequate.data,inadequate.meta,sha,b)?.pass).toBe(false);
    expect(parsePowerPlan(adequate.data,adequate.meta,sha,b)).toBeNull();
    expect(parsePowerPlan({...adequate.data,required_pairs:21},adequate.meta,sha,a)).toBeNull();
    expect(parsePowerPlan({...inadequate.data,planning_screen_pass:true},inadequate.meta,sha,b)).toBeNull();
    expect(parsePowerPlan(adequate.data,{...adequate.meta,request_count:1},sha,a)).toBeNull();
    expect(validPower({...a,pairSd:0})).toBe(false);
    expect(validPower({...a,assumedEffect:Infinity})).toBe(false);
    expect(validPower({...a,targetPower:1})).toBe(false);
  });
});
