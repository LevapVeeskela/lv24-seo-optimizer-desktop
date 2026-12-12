/** Parse exact ledger receipts. Never infer completion from transport success. */
const states = ["queued","running","cancel_requested","cancelled","succeeded","failed"] as const;
export type JobState = typeof states[number];
const phases = ["acquiring","analyzing","persisting"] as const;
export interface JobProgress {
  phase: typeof phases[number];
  observed_pages: number;
  http_requests: number;
  updated_at: number;
}
export interface ManagedJob {
  id: number;
  kind: "crawl";
  request_sha256: string;
  state: JobState;
  created_at: number;
  updated_at: number;
  lease_until: number | null;
  cancel_requested_at: number | null;
  finished_at: number | null;
  lease_expired: boolean;
  result_run_id?: number | null;
  progress?: JobProgress | null;
}
export interface JobPage {
  jobs: ManagedJob[];
  total: number;
  truncated: boolean;
  next_before_id: number | null;
}
const record = (v: unknown): v is Record<string,unknown> =>
  typeof v === "object" && v !== null && !Array.isArray(v);
const integer = (v:unknown): v is number => typeof v === "number" && Number.isSafeInteger(v) && v >= 0;
const positive = (v:unknown): v is number => integer(v) && v > 0;
const nullable = (v:unknown) => v === null || integer(v);
function parseProgress(v:unknown): JobProgress | null {
  if (!record(v) || !phases.includes(v.phase as JobProgress["phase"]) ||
      !integer(v.observed_pages) || v.observed_pages > 1000 ||
      !integer(v.http_requests) || !integer(v.updated_at)) return null;
  return {phase:v.phase as JobProgress["phase"],observed_pages:v.observed_pages,
    http_requests:v.http_requests,updated_at:v.updated_at};
}
export function parseJob(v:unknown): ManagedJob | null {
  if (!record(v) || !positive(v.id) || v.kind !== "crawl" ||
    typeof v.request_sha256 !== "string" || !/^[a-f0-9]{64}$/.test(v.request_sha256) ||
    !states.includes(v.state as JobState) ||
    !integer(v.created_at) || !integer(v.updated_at) ||
    !nullable(v.lease_until) || !nullable(v.cancel_requested_at) || !nullable(v.finished_at) ||
    typeof v.lease_expired !== "boolean" ||
    ("result_run_id" in v && v.result_run_id !== null && !positive(v.result_run_id))) return null;
  const progress = parseProgress(v.progress);
  if ("progress" in v && v.progress !== null && (!progress || v.state === "queued")) return null;
  const active = v.state === "running" || v.state === "cancel_requested";
  const terminal = ["cancelled","succeeded","failed"].includes(String(v.state));
  if (active !== (v.lease_until !== null) || terminal !== (v.finished_at !== null) ||
      (v.lease_expired && !active) ||
      (v.state === "cancel_requested" && v.cancel_requested_at === null) ||
      (v.state === "queued" && (v.cancel_requested_at !== null || v.result_run_id != null))) return null;
  return {
    id:v.id, kind:"crawl", request_sha256:v.request_sha256, state:v.state as JobState,
    created_at:v.created_at,updated_at:v.updated_at,lease_until:v.lease_until as number|null,
    cancel_requested_at:v.cancel_requested_at as number|null,finished_at:v.finished_at as number|null,
    lease_expired:v.lease_expired,
    ...("progress" in v ? {progress}:{}),
    ...("result_run_id" in v ? {result_run_id:v.result_run_id as number|null}:{}),
  };
}
export function parseJobPage(v:unknown): JobPage | null {
  if (!record(v) || !Array.isArray(v.jobs) || v.jobs.length > 200 ||
    !integer(v.total) || v.total < v.jobs.length || typeof v.truncated !== "boolean") return null;
  const jobs: ManagedJob[] = [];
  for (const raw of v.jobs) {
    const job = parseJob(raw);
    if (!job || (jobs.length > 0 && jobs[jobs.length-1].id <= job.id)) return null;
    jobs.push(job);
  }
  if (v.truncated ? !jobs.length || v.next_before_id !== jobs[jobs.length-1].id : v.next_before_id !== null) return null;
  return {jobs,total:v.total,truncated:v.truncated,next_before_id:v.next_before_id as number|null};
}

const dispositions = ["queued_not_claimed","terminal","active_lease",
  "expired_with_committed_run","expired_without_committed_run"] as const;
export interface RecoveryInspection {
  job: ManagedJob;
  disposition: typeof dispositions[number];
  linked_run: {id:number;status:string} | null;
  reconciliation?: {reconciled_at:number;outcome:"failed";evidence:"local_lifetime_guard"} | null;
}
export function parseRecovery(v:unknown): RecoveryInspection | null {
  if (!record(v) || v.worker_stop_confirmed !== false || v.replay_authorized !== false) return null;
  const job=parseJob(v.job);
  if (!job) return null;
  const active=job.state==="running" || job.state==="cancel_requested";
  if (v.active_identity_held !== (active || job.state==="queued")) return null;
  let linked: RecoveryInspection["linked_run"]=null;
  if (v.linked_run!==null) {
    const r=v.linked_run;
    if (!record(r) || !positive(r.id) || r.id!==job.result_run_id ||
        r.kind!=="crawl" || typeof r.status!=="string" || r.status.length>32) return null;
    linked={id:r.id,status:r.status};
  } else if (job.result_run_id!=null) return null;
  const expected=job.state==="queued"?"queued_not_claimed":!active?"terminal":
    !job.lease_expired?"active_lease":linked?"expired_with_committed_run":"expired_without_committed_run";
  if(v.disposition!==expected) return null;
  let reconciliation:RecoveryInspection["reconciliation"]=null;
  if ("reconciliation" in v && v.reconciliation!==null) {
    const audit=v.reconciliation;
    if (!record(audit) || !integer(audit.reconciled_at) || audit.outcome!=="failed" ||
        audit.evidence!=="local_lifetime_guard" || job.state!=="failed" ||
        audit.reconciled_at!==job.finished_at) return null;
    reconciliation={reconciled_at:audit.reconciled_at,outcome:"failed",evidence:"local_lifetime_guard"};
  }
  return {job,disposition:expected,linked_run:linked,...("reconciliation" in v?{reconciliation}:{})};
}

export function parseRecoveryReceipt(v:unknown,id:number,digest:string):ManagedJob|null {
  if (!record(v) || v.guard_released!==true || v.replay_started!==false || !integer(v.reconciled_at)) return null;
  const job=parseJob(v.job);
  return job && job.id===id && job.request_sha256===digest && job.state==="failed" &&
    job.finished_at===v.reconciled_at ? job:null;
}
