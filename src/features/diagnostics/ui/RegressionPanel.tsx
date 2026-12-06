import { useState } from "react";
import { observer } from "mobx-react-lite";
import { invoke } from "@tauri-apps/api/core";
import { useRootStore } from "@/app/providers/StoreProvider";
import { cliRun, type Envelope } from "@/shared/cli";
import { useI18n } from "@/shared/i18n";
import { Button } from "@/shared/ui/Button";
import { Notice } from "@/shared/ui/Notice";
import { parseRegression } from "../model/regressionGate";

export const RegressionPanel = observer(function RegressionPanel() {
  const {t}=useI18n();
  const {engine}=useRootStore();
  const [baseline,setBaseline]=useState<string|null>(null);
  const [candidate,setCandidate]=useState<string|null>(null);
  const [busy,setBusy]=useState(false);
  const [schema,setSchema]=useState(false);
  const [error,setError]=useState<string|null>(null);
  const [result,setResult]=useState<Envelope<unknown>|null>(null);
  const gate=result?.ok?parseRegression(result.data,result.meta,schema):null;
  const ready=!engine.offline&&!engine.loading&&engine.status?.engine?.compatible===true;
  async function pick(role:"baseline"|"candidate") {
    if(busy)return;
    setBusy(true);setError(null);
    try {
      const path=await invoke<string|null>("pick_regression_snapshot",{role});
      if(path!==null){(role==="baseline"?setBaseline:setCandidate)(path);setResult(null);}
    } catch(e){setError(String(e));} finally {setBusy(false);}
  }
  async function run(){
    if(!baseline||!candidate||!ready||busy)return;
    setBusy(true);setError(null);setResult(null);
    try{setResult(await cliRun(schema?"geo_schema_regression":"geo_regression",{args:{baselineFile:baseline,candidateFile:candidate}}));}
    finally{setBusy(false);}
  }
  return <section className="diagnostics-section">
    <h3>{t("diagnostics.regression.title")}</h3>
    <p className="muted small">{t("diagnostics.regression.hint")}</p>
    <Button type="button" disabled={busy} onClick={()=>void pick("baseline")}>{t("diagnostics.regression.baseline")}</Button>
    {baseline&&<p><code>{baseline}</code></p>}
    <Button type="button" disabled={busy} onClick={()=>void pick("candidate")}>{t("diagnostics.regression.candidate")}</Button>
    {candidate&&<p><code>{candidate}</code></p>}
    <label><input type="checkbox" checked={schema} disabled={busy} onChange={e=>{setSchema(e.target.checked);setResult(null);}} /> {t("diagnostics.regression.schema")}</label>
    <Button type="button" loading={busy} disabled={!ready||!baseline||!candidate||busy} onClick={()=>void run()}>{t("diagnostics.regression.run")}</Button>
    {error&&<Notice variant="error">{error}</Notice>}
    {result&&!result.ok&&<Notice variant="error">{result.error.code}: {result.error.message}</Notice>}
    {result?.ok&&!gate&&<Notice variant="error">{t("diagnostics.aeo.invalid")}</Notice>}
    {result?.ok&&gate&&<>
      <Notice variant={gate.state==="failed"?"error":"info"}>{t(`diagnostics.regression.${gate.state}` as const)} · {t("diagnostics.regression.exit")} {gate.exit}</Notice>
      <dl>
        <dt>{t("diagnostics.regression.baseline")}</dt><dd><code>{gate.baseline.sha256}</code> · {gate.baseline.bytes} B</dd>
        <dt>{t("diagnostics.regression.candidate")}</dt><dd><code>{gate.candidate.sha256}</code> · {gate.candidate.bytes} B</dd>
      </dl>
      {gate.rows&&<div className="table-wrap"><table className="table"><thead><tr>
        <th>{t("diagnostics.regression.rule")}</th><th>{t("diagnostics.regression.before")}</th><th>{t("diagnostics.regression.after")}</th>{schema&&<><th>{t("diagnostics.regression.incompleteBefore")}</th><th>{t("diagnostics.regression.incompleteAfter")}</th></>}<th>{t("diagnostics.regression.blocking")}</th>
      </tr></thead><tbody>{gate.rows.map(row=><tr key={row.key}><td>{row.key}{row.severity&&<small> · {row.severity}</small>}</td><td>{row.before}</td><td>{row.after}</td>{schema&&<><td>{row.incompleteBefore}</td><td>{row.incompleteAfter}</td></>}<td>{row.blocking?"✓":"—"}</td></tr>)}</tbody></table></div>}
      {Array.isArray(result.meta.limitations)&&<ul className="report-notes">{result.meta.limitations.filter((v):v is string=>typeof v==="string").map((v,i)=><li key={i}>{v}</li>)}</ul>}
      {result.warnings.length>0&&<ul>{result.warnings.map((v,i)=><li key={i}>{v}</li>)}</ul>}
    </>}
  </section>;
});
