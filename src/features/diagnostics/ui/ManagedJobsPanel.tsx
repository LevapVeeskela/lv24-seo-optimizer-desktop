import { useRef, useState } from "react";
import { observer } from "mobx-react-lite";
import { useRootStore } from "@/app/providers/StoreProvider";
import { engineFeatureState } from "@/entities/engine/model/types";
import { cliRun, type CliArgs, type CliCommandId } from "@/shared/cli";
import { useI18n } from "@/shared/i18n";
import { Button } from "@/shared/ui/Button";
import { Field } from "@/shared/ui/Field";
import { Input } from "@/shared/ui/Input";
import { Notice } from "@/shared/ui/Notice";
import { parseJob, parseJobPage, parseRecovery, parseRecoveryReceipt, type JobPage, type ManagedJob, type RecoveryInspection } from "../model/managedJobs";

export const ManagedJobsPanel = observer(function ManagedJobsPanel() {
  const {engine} = useRootStore();
  const {t} = useI18n();
  const configPath = engine.status?.configPath;
  const ready = !!configPath && !engine.offline && !engine.loading &&
    engineFeatureState(engine.status,"job.foreground_crawl.v1") === "supported";
  return <section className="diagnostics-section">
    <h3>{t("jobs.title")}</h3>
    <p className="muted small">{t("jobs.hint")}</p>
    {ready && configPath ? <JobWorkspace key={configPath} configPath={configPath} recoverySupported={engineFeatureState(engine.status,"job.recovery_inspection.v1")==="supported"} recoveryWrite={engineFeatureState(engine.status,"job.recovery_guard.v1")==="supported"}/> :
      <Notice variant="info">{t("jobs.unavailable")}</Notice>}
  </section>;
});

function JobWorkspace({configPath,recoverySupported,recoveryWrite}:{configPath:string;recoverySupported:boolean;recoveryWrite:boolean}) {
  const {t} = useI18n();
  const [page,setPage] = useState<JobPage|null>(null);
  const [url,setUrl] = useState("");
  const [max,setMax] = useState("100");
  const [id,setId] = useState("");
  const [recovery,setRecovery] = useState<RecoveryInspection|null>(null);
  const [receipt,setReceipt] = useState<ManagedJob|null>(null);
  const [runReceipt,setRunReceipt] = useState<ManagedJob|null>(null);
  const [error,setError] = useState("");
  const [busy,setBusy] = useState(false);
  const [running,setRunning] = useState(false);
  const busyRef = useRef(false);
  const runRef = useRef(false);
  const jobId = Number(id);
  const validId = /^[1-9][0-9]*$/.test(id) && Number.isSafeInteger(jobId);
  const n = Number(max);
  const validRequest = /^https?:\/\//.test(url) && url.length <= 2048 &&
    !/[\s#\\]/.test(url) && Number.isInteger(n) && n >= 1 && n <= 1000;
  const request = {jobStartUrl:url,jobMaxUrls:n};
  async function control(command:CliCommandId,args:CliArgs) {
    if (busyRef.current) return;
    busyRef.current=true;setBusy(true);setError("");setReceipt(null);setRecovery(null);
    try {
      const res = await cliRun<unknown>(command,{configPath,args});
      if (!res.ok) {setError(res.error.code+": "+res.error.message);return;}
      if (command==="job_list") {
        const parsed=parseJobPage(res.data);
        setPage(parsed);
        if (!parsed) setError(t("jobs.invalid"));
      } else if (command==="job_recover_inspect") {
        const inspected=parseRecovery(res.data);
        if (!inspected || inspected.job.id!==args.jobId) {setError(t("jobs.invalid"));return;}
        setRecovery(inspected);setPage(null);
      } else if (command==="job_recover_failed") {
        const job=parseRecoveryReceipt(res.data,args.jobId!,args.jobRequestSha256!);
        if (!job) {setError(t("jobs.invalid"));return;}
        setReceipt(job);setPage(null);
      } else {
        const job=parseJob((res.data as {job?:unknown}|null)?.job);
        if (!job || (args.jobId !== undefined && job.id !== args.jobId)) {setError(t("jobs.invalid"));return;}
        setId(String(job.id));setReceipt(job);
        setPage(null);
      }
    } finally {busyRef.current=false;setBusy(false);}
  }
  async function run() {
    if (runRef.current || !validId || !validRequest) return;
    runRef.current=true;setRunning(true);setError("");setRunReceipt(null);setRecovery(null);setReceipt(null);
    try {
      const res=await cliRun<unknown>("job_run",{configPath,args:{jobId,...request}});
      if (!res.ok) {setError(res.error.code+": "+res.error.message);return;}
      const receipt=parseJob(res.meta.job ?? (res.data as {job?:unknown}|null)?.job);
      if (!receipt || receipt.id!==jobId || !["succeeded","failed","cancelled"].includes(receipt.state)) {setError(t("jobs.invalid"));return;}
      setRunReceipt(receipt);
      setPage(null);
    } finally {runRef.current=false;setRunning(false);}
  }
  return <>
    <Notice variant="info">{t("jobs.caution")}</Notice>
    <Field id="job-url" label={t("jobs.url")}>
      <Input id="job-url" value={url} maxLength={2048} disabled={running}
        onChange={e=>setUrl(e.target.value)}/>
    </Field>
    <Field id="job-max" label={t("jobs.max")}>
      <Input id="job-max" type="number" min={1} max={1000} value={max} disabled={running}
        onChange={e=>setMax(e.target.value)}/>
    </Field>
    <Button disabled={busy||running||!validRequest} onClick={()=>void control("job_start",request)}>{t("jobs.queue")}</Button>
    <Field id="job-id" label={t("jobs.id")}>
      <Input id="job-id" value={id} inputMode="numeric" disabled={running}
        onChange={e=>setId(e.target.value)}/>
    </Field>
    <Button disabled={busy||running||!validId||!validRequest} loading={running}
      onClick={()=>void run()}>{t("jobs.run")}</Button>
    <Button variant="secondary" disabled={busy||!validId}
      onClick={()=>void control("job_status",{jobId})}>{t("jobs.status")}</Button>
    {recoverySupported && <Button variant="secondary" disabled={busy||!validId}
      onClick={()=>void control("job_recover_inspect",{jobId})}>{t("jobs.recoverInspect")}</Button>}
    <Button variant="secondary" disabled={busy||!validId}
      onClick={()=>void control("job_cancel",{jobId})}>{t("jobs.cancel")}</Button>
    <Button variant="secondary" disabled={busy}
      onClick={()=>void control("job_list",{jobLimit:50})}>{t("jobs.refresh")}</Button>
    {error && <Notice variant="error">{error}</Notice>}
    {recovery && <Notice variant="info">
      #{recovery.job.id} - {t(("jobs.recovery."+recovery.disposition) as `jobs.recovery.${RecoveryInspection["disposition"]}`)}
      {recovery.linked_run && (" - "+t("jobs.result")+": "+recovery.linked_run.id+" ("+recovery.linked_run.status+")")}
      <JobCheckpoint job={recovery.job}/>
      <p>{t("jobs.noReplay")}</p>
      {recovery.reconciliation && <p>{t("jobs.reconciled")}: {recovery.reconciliation.reconciled_at}</p>}
      {recoveryWrite && recovery.job.id===jobId && recovery.job.lease_expired &&
        <Button variant="secondary" disabled={busy||running}
          onClick={()=>void control("job_recover_failed",{jobId,jobRequestSha256:recovery.job.request_sha256})}>
          {t("jobs.recoverFailed")}
        </Button>}
    </Notice>}
    {receipt && <Notice variant="info">{t("jobs.status")}: #{receipt.id} - {receipt.state}
      {receipt.lease_expired ? " - "+t("jobs.expired") : ""}
      {receipt.result_run_id != null ? " - "+t("jobs.result")+": "+receipt.result_run_id : ""}<JobCheckpoint job={receipt}/></Notice>}
    {runReceipt && <Notice variant="info">{t("jobs.run")}: #{runReceipt.id} - {runReceipt.state}
      {runReceipt.result_run_id != null ? " - "+t("jobs.result")+": "+runReceipt.result_run_id : ""}<JobCheckpoint job={runReceipt}/></Notice>}
    {page && <>
      <p>{t("jobs.total")}: {page.total}</p>
      <div className="table-wrap"><table className="table"><thead><tr>
        <th>{t("jobs.id")}</th><th>{t("jobs.status")}</th><th>{t("jobs.result")}</th><th>{t("jobs.progress")}</th><th>SHA-256</th>
      </tr></thead><tbody>{page.jobs.map(job=><tr key={job.id}>
        <td><Button variant="secondary" disabled={running} onClick={()=>setId(String(job.id))}>{job.id}</Button></td>
        <td>{job.state}{job.lease_expired ? " — "+t("jobs.expired") : ""}</td>
        <td>{job.result_run_id ?? "—"}</td><td><JobCheckpoint job={job}/></td><td><code>{job.request_sha256}</code></td>
      </tr>)}</tbody></table></div>
      {page.next_before_id!==null && <Button variant="secondary" disabled={busy}
        onClick={()=>void control("job_list",{jobLimit:50,jobBeforeId:page.next_before_id!})}>{t("jobs.next")}</Button>}
    </>}
  </>;
}

function JobCheckpoint({job}:{job:ManagedJob}) {
  const {t}=useI18n();
  const p=job.progress;
  if (!p) return <span>{t("jobs.noProgress")}</span>;
  return <span>{t(("jobs.phase."+p.phase) as `jobs.phase.${typeof p.phase}`)}: {p.observed_pages} {t("jobs.pages")}, {p.http_requests} {t("jobs.requests")}
    {"; "}{t("jobs.checkpointAt")}: {p.updated_at}</span>;
}
