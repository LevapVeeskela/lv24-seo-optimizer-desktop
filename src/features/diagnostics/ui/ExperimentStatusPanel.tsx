import { useState } from "react";
import { observer } from "mobx-react-lite";
import { useRootStore } from "@/app/providers/StoreProvider";
import { engineFeatureState } from "@/entities/engine/model/types";
import { cliRun, type Envelope } from "@/shared/cli";
import { pickDirectory } from "@/shared/desktop/dialog";
import { useI18n } from "@/shared/i18n";
import { Button } from "@/shared/ui/Button";
import { Field } from "@/shared/ui/Field";
import { Input } from "@/shared/ui/Input";
import { Notice } from "@/shared/ui/Notice";
import { ExperimentEvaluationPanel } from "./ExperimentEvaluationPanel";
import { ExperimentDraftPanel } from "./ExperimentDraftPanel";
import { ExperimentPreparationPanel } from "./ExperimentPreparationPanel";
import { parseExperimentStatus, parseExperimentDecision, type ExperimentReason } from "../model/experimentStatus";

export const ExperimentStatusPanel=observer(function ExperimentStatusPanel(){
  const {t}=useI18n();
  const {engine}=useRootStore();
  const [archive,setArchive]=useState("");
  const [protocol,setProtocol]=useState("");
  const [draftName,setDraftName]=useState("protocol.json");
  const [busy,setBusy]=useState(false);
  const [reason,setReason]=useState<ExperimentReason>("data_unavailable");
  const [decisionResult,setDecisionResult]=useState<{key:string;value:Envelope<unknown>;recorded:boolean;expected?:string}|null>(null);
  const [pickError,setPickError]=useState(false);
  const [result,setResult]=useState<{archive:string;protocol:string;value:Envelope<unknown>}|null>(null);
  const supported=!engine.loading&&!engine.offline&&engineFeatureState(engine.status,"report.experiment_status.v1")==="supported";
  const preparationSupported=!engine.loading&&!engine.offline&&["report.experiment_archive.v1","report.experiment_power.v1"].some(f=>engineFeatureState(engine.status,f)==="supported");
  const usable=supported||preparationSupported;
  const valid=!!archive&&/^[a-f0-9]{64}$/.test(protocol);
  const envelope=supported&&result?.archive===archive&&result?.protocol===protocol?result.value:null;
  const status=envelope?.ok?parseExperimentStatus(envelope.data,protocol,envelope.meta.truncated):null;
  const decisionSupported=supported&&engineFeatureState(engine.status,"report.experiment_decision.v1")==="supported";
  const decision=status?.results.length?"completed" as const:"cancelled" as const;
  const decisionReason:ExperimentReason=decision==="completed"?"review_finished":reason;
  const decisionArgs={experimentArchive:archive,protocolSha256:protocol,experimentDecision:decision,experimentReason:decisionReason,expectedResults:status?.results.map(r=>r.digest)??[]};
  const decisionKey=JSON.stringify(decisionArgs);
  const decisionEnvelope=decisionSupported&&decisionResult?.key===decisionKey?decisionResult.value:null;
  const receipt=decisionEnvelope?.ok&&decisionResult?parseExperimentDecision(decisionEnvelope.data,decisionEnvelope.meta,protocol,decision,decisionReason,decisionArgs.expectedResults,decisionResult.recorded,decisionResult.expected):null;
  async function decide(recorded:boolean){
    if(!decisionSupported||!status||status.terminal||busy||(recorded&&(!receipt||receipt.recorded)))return;
    const expected=recorded?receipt?.digest:undefined;
    setBusy(true);setDecisionResult(null);
    try{
      const value=await cliRun(recorded?"experiment_decision_record":"experiment_decision_preview",{args:{...decisionArgs,...(expected?{decisionSha256:expected}:{})}});
      setDecisionResult({key:decisionKey,value,recorded,expected});
      if(recorded&&value.ok&&parseExperimentDecision(value.data,value.meta,protocol,decision,decisionReason,decisionArgs.expectedResults,true,expected)){
        const refreshed=await cliRun("experiment_status",{args:{experimentArchive:archive,protocolSha256:protocol}});
        setResult({archive,protocol,value:refreshed});
      }
    }finally{setBusy(false);}
  }
  async function pick(){
    if(!usable||busy)return;
    setBusy(true);setPickError(false);
    try{
      const path=await pickDirectory();
      if(path){setArchive(path);setDraftName("protocol.json");setResult(null);setDecisionResult(null);}
    }catch{setPickError(true);}finally{setBusy(false);}
  }
  async function run(){
    if(!supported||busy||!valid)return;
    setBusy(true);setResult(null);setDecisionResult(null);setPickError(false);
    try{
      const value=await cliRun("experiment_status",{args:{experimentArchive:archive,protocolSha256:protocol}});
      setResult({archive,protocol,value});
    }finally{setBusy(false);}
  }
  return <section className="diagnostics-section">
    <h3>{t("diagnostics.experiment.title")}</h3>
    <p className="muted small">{t("diagnostics.experiment.hint")}</p>
    {!supported&&<Notice variant="info">{t("diagnostics.experiment.unavailable")}</Notice>}
    {pickError&&<Notice variant="error">{t("diagnostics.experiment.pickError")}</Notice>}
    <form onSubmit={e=>{e.preventDefault();void run();}}>
      <Field id="experiment-archive" label={t("diagnostics.experiment.archive")}>
        <Input id="experiment-archive" readOnly value={archive}/>
        <Button type="button" variant="secondary" disabled={!usable||busy} onClick={()=>void pick()}>{t("diagnostics.experiment.pick")}</Button>
      </Field>
      <Field id="experiment-protocol" label={t("diagnostics.experiment.protocol")} required>
        <Input id="experiment-protocol" required maxLength={64} pattern="[a-f0-9]{64}" value={protocol}
          disabled={!usable||busy} onChange={e=>{setProtocol(e.target.value);setDraftName("protocol.json");setResult(null);setDecisionResult(null);}}/>
      </Field>
      <Button type="submit" loading={busy} disabled={!supported||!valid}>{t("diagnostics.experiment.run")}</Button>
    </form>
    {preparationSupported&&engineFeatureState(engine.status,"report.experiment_archive.v1")==="supported"&&<ExperimentDraftPanel key={archive} archive={archive} busy={busy} setBusy={setBusy} onSaved={(name,sha)=>{setDraftName(name);setProtocol(sha);setResult(null);setDecisionResult(null);}}/>}
    {preparationSupported&&<ExperimentPreparationPanel key={JSON.stringify([archive,protocol,draftName])} archive={archive} protocol={protocol} initialName={draftName} busy={busy} setBusy={setBusy} onRegistered={()=>{setResult(null);setDecisionResult(null);}}/>}
    {envelope&&!envelope.ok&&<Notice variant="error">{envelope.error.code}: {envelope.error.message}</Notice>}
    {envelope?.ok&&!status&&<Notice variant="error">{t("diagnostics.aeo.invalid")}</Notice>}
    {envelope?.ok&&status&&<>
      <Notice variant="info">{t("diagnostics.experiment.scope")}</Notice>
      {envelope.meta.truncated!==false&&<Notice variant="info">{t("diagnostics.aeo.partial")}</Notice>}
      <dl>
        <dt>{t("diagnostics.experiment.state")}</dt><dd>{status.state}</dd>
        <dt>{t("diagnostics.experiment.pairs")}</dt><dd>{status.declared}</dd>
        <dt>{t("diagnostics.experiment.window")}</dt><dd>{status.start} / {status.days}</dd>
        <dt>{t("diagnostics.experiment.terminal")}</dt><dd>{status.terminal?status.terminal.decision+" / "+status.terminal.reason:"—"}</dd>
        {status.terminal&&<><dt>SHA-256</dt><dd><code>{status.terminal.digest}</code></dd></>}
      </dl>
      {!status.terminal&&<ExperimentEvaluationPanel key={JSON.stringify([archive,protocol,engine.status?.configPath])} archive={archive} protocol={protocol} busy={busy} setBusy={setBusy} onArchived={async()=>{setDecisionResult(null);const value=await cliRun("experiment_status",{args:{experimentArchive:archive,protocolSha256:protocol}});setResult({archive,protocol,value});}}/>}
      <h4>{t("diagnostics.experiment.results")} ({status.results.length})</h4>
      {status.results.map(row=><details key={row.digest}>
        <summary>{row.verdict} · {row.digest.slice(0,12)}</summary>
        <p><code>{row.digest}</code></p>
        <dl><dt>{t("diagnostics.experiment.observed")}</dt><dd>{row.observed}</dd>
          <dt>{t("diagnostics.experiment.missing")}</dt><dd>{row.missing}</dd>
          <dt>{t("diagnostics.experiment.low")}</dt><dd>{row.low}</dd>
          {Object.entries(row.confounders).map(([k,v])=><div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}
        </dl>
        {row.reasons.length>0&&<ul>{row.reasons.map((r,i)=><li key={i}>{r}</li>)}</ul>}
      </details>)}
      {Array.isArray(envelope.meta.limitations)&&<ul className="report-notes">{envelope.meta.limitations.filter((v):v is string=>typeof v==="string").map((v,i)=><li key={i}>{v}</li>)}</ul>}
      {decisionSupported&&!status.terminal&&<>
        <h4>{t("diagnostics.experiment.decisionTitle")}</h4>
        <Notice variant="info">{t("diagnostics.experiment.decisionHint")}</Notice>
        <p>{decision} · {decisionReason} · {status.results.length} {t("diagnostics.experiment.results")}</p>
        {decision==="cancelled"&&<Field id="experiment-reason" label={t("diagnostics.experiment.reason")}>
          <select id="experiment-reason" value={reason} disabled={busy} onChange={e=>{
            const v=e.target.value;
            if(v==="intervention_cancelled"||v==="data_unavailable"||v==="protocol_error"){setReason(v);setDecisionResult(null);}
          }}>
            <option value="intervention_cancelled">intervention_cancelled</option>
            <option value="data_unavailable">data_unavailable</option>
            <option value="protocol_error">protocol_error</option>
          </select>
        </Field>}
        <Button type="button" variant="secondary" disabled={busy} onClick={()=>void decide(false)}>{t("diagnostics.experiment.decisionPreview")}</Button>
        {receipt&&!receipt.recorded&&<><p><code>{receipt.digest}</code></p>
          <Button type="button" disabled={busy} onClick={()=>void decide(true)}>{t("diagnostics.experiment.decisionRecord")}</Button></>}
      </>}
      {decisionEnvelope&&!decisionEnvelope.ok&&<Notice variant="error">{decisionEnvelope.error.code}: {decisionEnvelope.error.message}</Notice>}
      {decisionEnvelope?.ok&&!receipt&&<Notice variant="error">{t("diagnostics.aeo.invalid")}</Notice>}
      {receipt?.recorded&&<Notice variant="info">{t("diagnostics.experiment.decisionRecorded")} · {receipt.digest}</Notice>}
      {envelope.warnings.length>0&&<ul>{envelope.warnings.map((v,i)=><li key={i}>{v}</li>)}</ul>}
    </>}
  </section>;
});
