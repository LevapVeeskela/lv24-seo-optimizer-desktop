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
import { parseExperimentStatus } from "../model/experimentStatus";

export const ExperimentStatusPanel=observer(function ExperimentStatusPanel(){
  const {t}=useI18n();
  const {engine}=useRootStore();
  const [archive,setArchive]=useState("");
  const [protocol,setProtocol]=useState("");
  const [busy,setBusy]=useState(false);
  const [pickError,setPickError]=useState(false);
  const [result,setResult]=useState<{archive:string;protocol:string;value:Envelope<unknown>}|null>(null);
  const supported=!engine.loading&&!engine.offline&&engineFeatureState(engine.status,"report.experiment_status.v1")==="supported";
  const valid=!!archive&&/^[a-f0-9]{64}$/.test(protocol);
  const envelope=supported&&result?.archive===archive&&result?.protocol===protocol?result.value:null;
  const status=envelope?.ok?parseExperimentStatus(envelope.data,protocol,envelope.meta.truncated):null;
  async function pick(){
    if(!supported||busy)return;
    setBusy(true);setPickError(false);
    try{
      const path=await pickDirectory();
      if(path){setArchive(path);setResult(null);}
    }catch{setPickError(true);}finally{setBusy(false);}
  }
  async function run(){
    if(!supported||busy||!valid)return;
    setBusy(true);setResult(null);setPickError(false);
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
        <Button type="button" variant="secondary" disabled={!supported||busy} onClick={()=>void pick()}>{t("diagnostics.experiment.pick")}</Button>
      </Field>
      <Field id="experiment-protocol" label={t("diagnostics.experiment.protocol")} required>
        <Input id="experiment-protocol" required maxLength={64} pattern="[a-f0-9]{64}" value={protocol}
          disabled={!supported||busy} onChange={e=>{setProtocol(e.target.value);setResult(null);}}/>
      </Field>
      <Button type="submit" loading={busy} disabled={!supported||!valid}>{t("diagnostics.experiment.run")}</Button>
    </form>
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
      {envelope.warnings.length>0&&<ul>{envelope.warnings.map((v,i)=><li key={i}>{v}</li>)}</ul>}
    </>}
  </section>;
});
