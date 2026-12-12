/** Parse exact ledger receipts. Never infer completion from transport success. */
const states = ["queued","running","cancel_requested","cancelled","succeeded","failed"] as const;
export type JobState = typeof states[number];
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
export function parseJob(v:unknown): ManagedJob | null {
  if (!record(v) || !positive(v.id) || v.kind !== "crawl" ||
    typeof v.request_sha256 !== "string" || !/^[a-f0-9]{64}$/.test(v.request_sha256) ||
    !states.includes(v.state as JobState) ||
    !integer(v.created_at) || !integer(v.updated_at) ||
    !nullable(v.lease_until) || !nullable(v.cancel_requested_at) || !nullable(v.finished_at) ||
    typeof v.lease_expired !== "boolean" ||
    ("result_run_id" in v && v.result_run_id !== null && !positive(v.result_run_id))) return null;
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
