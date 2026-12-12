import {describe,expect,it} from "vitest";
import {parseJob,parseJobPage,parseRecovery} from "./managedJobs";
import first from "./managed-jobs-page.fixture.json";
import older from "./managed-jobs-older.fixture.json";
import status from "./managed-job-status.fixture.json";
import progress from "./managed-progress-page.fixture.json";
import recovery from "./managed-recovery.fixture.json";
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

describe("schema-16 checkpoints and recovery evidence",()=>{
  it("parses actual checkpoints and non-authorizing recovery",()=>{
    const page=parseJobPage(progress.data);
    expect(page?.jobs.map(j=>j.progress?.http_requests)).toEqual([4,3]);
    expect(page?.jobs[1].progress?.phase).toBe("persisting");
    expect(parseRecovery(recovery.data)?.disposition).toBe("expired_with_committed_run");
    expect(parseRecovery(recovery.data)?.linked_run?.status).toBe("partial");
    expect(parseJob(first.data.jobs[0])?.progress).toBeUndefined();
  });
  it("rejects forged checkpoint and recovery authority",()=>{
    const job=progress.data.jobs[0];
    for(const invalid of [
      {...job.progress,phase:"complete"}, {...job.progress,observed_pages:1001},
      {...job.progress,http_requests:-1}, {...job.progress,updated_at:0.5}
    ]) expect(parseJob({...job,progress:invalid})).toBeNull();
    expect(parseJob({...first.data.jobs[0],progress:job.progress})).toBeNull();
    for(const invalid of [
      {...recovery.data,replay_authorized:true},
      {...recovery.data,worker_stop_confirmed:true},
      {...recovery.data,active_identity_held:false},
      {...recovery.data,linked_run:null},
      {...recovery.data,disposition:"terminal"},
    ]) expect(parseRecovery(invalid)).toBeNull();
  });
});

import failed from "./managed-recovery-failed.fixture.json";
import audit from "./managed-reconciliation-audit.fixture.json";
import {parseRecoveryReceipt} from "./managedJobs";

describe("schema-17 guarded recovery",()=>{
  it("validates actual failed reconciliation and durable audit",()=>{
    const data=failed.data;
    const receipt=parseRecoveryReceipt(data,data.job.id,data.job.request_sha256);
    expect(receipt?.state).toBe("failed");
    expect(receipt?.result_run_id).toBe(1);
    expect(parseRecovery(audit.data)?.reconciliation?.evidence).toBe("local_lifetime_guard");
    for(const invalid of [
      {...data,guard_released:false},{...data,replay_started:true},
      {...data,reconciled_at:0},{...data,job:{...data.job,state:"succeeded"}},
    ]) expect(parseRecoveryReceipt(invalid,data.job.id,data.job.request_sha256)).toBeNull();
    expect(parseRecoveryReceipt(data,data.job.id+1,data.job.request_sha256)).toBeNull();
    expect(parseRecoveryReceipt(data,data.job.id,"b".repeat(64))).toBeNull();
    expect(parseRecovery({...audit.data,reconciliation:{...audit.data.reconciliation,outcome:"succeeded"}})).toBeNull();
  });
});
