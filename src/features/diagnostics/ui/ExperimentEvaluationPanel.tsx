import { useState } from "react";
import { observer } from "mobx-react-lite";
import { useRootStore } from "@/app/providers/StoreProvider";
import { engineFeatureState } from "@/entities/engine/model/types";
import { cliRun, type Envelope } from "@/shared/cli";
import { useI18n } from "@/shared/i18n";
import { Button } from "@/shared/ui/Button";
import { Field } from "@/shared/ui/Field";
import { Input } from "@/shared/ui/Input";
import { Notice } from "@/shared/ui/Notice";
import { parseEvaluation, CONFOUNDERS, ATTESTATIONS, type Attestation } from "../model/experimentEvaluation";

interface Props {archive:string;protocol:string;busy:boolean;setBusy:(v:boolean)=>void;onArchived:()=>Promise<void>}
export const ExperimentEvaluationPanel=observer(function ExperimentEvaluationPanel({archive,protocol,busy,setBusy,onArchived}:Props){
  const {t}=useI18n();
  const {engine}=useRootStore();
  const workspace=engine.status?.configPath??"";
  const supported=!!workspace&&!engine.loading&&!engine.offline&&engineFeatureState(engine.status,"report.experiment_result_binding.v1")==="supported";
  const [collections,setCollections]=useState(["","",""]);
  const [confounders,setConfounders]=useState<Attestation[]>(["unknown","unknown","unknown","unknown"]);
  const [result,setResult]=useState<{key:string;value:Envelope<unknown>;write:boolean;expected?:string}|null>(null);
  const args={experimentArchive:archive,protocolSha256:protocol,experimentCollections:collections,experimentConfounders:confounders};
  const key=JSON.stringify([workspace,args]);
  const valid=!!archive&&/^[a-f0-9]{64}$/.test(protocol)&&collections.every(v=>/^[a-f0-9]{64}$/.test(v))&&new Set(collections).size===3;
  const envelope=supported&&result?.key===key?result.value:null;
  const parsed=envelope?.ok&&result?parseEvaluation(envelope.data,envelope.meta,protocol,collections,confounders,result.write,result.expected):null;
  async function evaluate(write:boolean){
    if(!supported||busy||!valid||(write&&(!parsed||result?.write)))return;
    const expected=write?parsed?.digest:undefined;
    setBusy(true);setResult(null);
    try{
      const value=await cliRun(write?"experiment_evaluation_archive":"experiment_evaluation_preview",{
        configPath:workspace,args:{...args,...(expected?{experimentResultSha256:expected}:{})}
      });
      setResult({key,value,write,expected});
      if(write&&value.ok&&parseEvaluation(value.data,value.meta,protocol,collections,confounders,true,expected))await onArchived();
    }finally{setBusy(false);}
  }
  if(!supported)return null;
  return <section className="diagnostics-section">
    <h4>{t("diagnostics.experiment.evaluateTitle")}</h4>
    <Notice variant="info">{t("diagnostics.experiment.evaluateHint")}</Notice>
    {collections.map((v,i)=><Field key={i} id={`experiment-window-${i}`} label={`${["Pre 1","Pre 2","Post"][i]} — SHA-256`}>
      <Input id={`experiment-window-${i}`} value={v} maxLength={64} disabled={busy} onChange={e=>{setCollections(old=>old.map((x,j)=>i===j?e.target.value:x));setResult(null);}}/>
    </Field>)}
    {CONFOUNDERS.map((k,i)=><Field key={k} id={`experiment-confounder-${i}`} label={k}>
      <select id={`experiment-confounder-${i}`} value={confounders[i]} disabled={busy} onChange={e=>{
        const v=e.target.value as Attestation;
        if(ATTESTATIONS.includes(v)){setConfounders(old=>old.map((x,j)=>i===j?v:x));setResult(null);}
      }}>
        {ATTESTATIONS.map(v=><option key={v} value={v}>{v}</option>)}
      </select>
    </Field>)}
    <Button type="button" variant="secondary" disabled={busy||!valid} onClick={()=>void evaluate(false)}>{t("diagnostics.experiment.evaluatePreview")}</Button>
    {envelope&&!envelope.ok&&<Notice variant="error">{envelope.error.code}: {envelope.error.message}</Notice>}
    {envelope?.ok&&!parsed&&<Notice variant="error">{t("diagnostics.aeo.invalid")}</Notice>}
    {parsed&&<>
      <Notice variant="info">{parsed.verdict} · {t("diagnostics.experiment.scope")}</Notice>
      <p>{parsed.hypothesis}</p>
      <dl>
        <dt>{t("diagnostics.experiment.pairs")}</dt><dd>{parsed.declared}</dd>
        <dt>{t("diagnostics.experiment.observed")}</dt><dd>{parsed.observed}</dd>
        <dt>{t("diagnostics.experiment.missing")}</dt><dd>{parsed.missing}</dd>
        <dt>{t("diagnostics.experiment.low")}</dt><dd>{parsed.low}</dd>
        <dt>MDE</dt><dd>{parsed.mde}</dd>
        <dt>{t("diagnostics.experiment.effect")}</dt><dd>{parsed.effect??"—"}</dd>
        <dt>{t("diagnostics.experiment.interval")}</dt><dd>{parsed.ci?.join(" / ")??"—"}</dd>
        <dt>{t("diagnostics.experiment.pretrend")}</dt><dd>{parsed.pretrend??"—"} · {parsed.pretrendCi?.join(" / ")??"—"}</dd>
      </dl>
      <ul>{parsed.windows.map((w,i)=><li key={i}>{w.start} / {w.end} · {w.coverage}</li>)}</ul>
      <ul>{parsed.reasons.map((r,i)=><li key={i}>{r}</li>)}</ul>
      {Array.isArray(envelope?.meta.limitations)&&<ul className="report-notes">{envelope.meta.limitations.filter((v):v is string=>typeof v==="string").map((v,i)=><li key={i}>{v}</li>)}</ul>}
      <p><code>{parsed.digest}</code></p>
      {result?.write?<Notice variant="info">{t("diagnostics.experiment.archived")}</Notice>:<Button type="button" disabled={busy} onClick={()=>void evaluate(true)}>{t("diagnostics.experiment.archiveResult")}</Button>}
    </>}
  </section>;
});
