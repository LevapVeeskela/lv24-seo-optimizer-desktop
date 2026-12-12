import {describe,expect,it} from "vitest";
import {parseJob,parseJobPage} from "./managedJobs";
import first from "./managed-jobs-page.fixture.json";
import older from "./managed-jobs-older.fixture.json";
import status from "./managed-job-status.fixture.json";
describe("managed jobs from actual schema-15 CLI responses",()=>{
  it("preserves queued, expired running, cancelled, and result-linked completion",()=>{
    const page=parseJobPage(first.data);
    expect(page?.jobs.map(j=>j.state)).toEqual(["queued","running","cancelled"]);
    expect(page?.next_before_id).toBe(2);
    expect(page?.jobs[1].lease_expired).toBe(true);
    expect(parseJob(status.data.job)?.state).toBe("running");
    expect(parseJobPage(older.data)?.jobs[0].result_run_id).toBe(1);
    expect(parseJobPage(older.data)?.jobs[0].state).toBe("succeeded");
  });
  it("rejects malformed, duplicate, forged terminal and cursor states",()=>{
    const job=first.data.jobs[0];
    for(const invalid of [
      {...job,id:0}, {...job,id:Number.MAX_SAFE_INTEGER+1},
      {...job,state:"succeeded"}, {...job,lease_expired:true},
      {...job,request_sha256:"bad"}, {...job,result_run_id:1},
      {...job,kind:"sync"}, {...job,state:"cancel_requested",lease_until:123}
    ]) expect(parseJob(invalid)).toBeNull();
    expect(parseJobPage({...first.data,next_before_id:4})).toBeNull();
    expect(parseJobPage({...first.data,jobs:[job,job]})).toBeNull();
    expect(parseJobPage({...first.data,jobs:[...first.data.jobs].reverse()})).toBeNull();
  });
});
