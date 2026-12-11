import { useState } from "react";
import { observer } from "mobx-react-lite";
import { useRootStore } from "@/app/providers/StoreProvider";
import { engineFeatureState } from "@/entities/engine/model/types";
import { cliRun,type Envelope } from "@/shared/cli";
import { useI18n } from "@/shared/i18n";
import { Button } from "@/shared/ui/Button";
import { Field } from "@/shared/ui/Field";
import { Input } from "@/shared/ui/Input";
import { Notice } from "@/shared/ui/Notice";
import { type parseActionCatalogue } from "../model/actionCatalogue";
import { type GraphRequest } from "../model/evidenceGraph";
import { parseConsilium,parseReviewAttempts,validReviewAgents,PROVIDERS,type ReviewProvider } from "../model/consilium";

type Catalogue=NonNullable<Awaited<ReturnType<typeof parseActionCatalogue>>>;
export const LocalConsiliumPanel=observer(function LocalConsiliumPanel({catalogue,request,workspace,locked,onSelect,onBusy}:{
  catalogue:Catalogue;request:GraphRequest;workspace:string;locked:boolean;
  onSelect:(id:string)=>void;onBusy:(busy:boolean)=>void;
}){
  const {t}=useI18n();
  const {engine}=useRootStore();
  const [plannerModel,setPlanner]=useState("");
  const [plannerProvider,setPlannerProvider]=useState<ReviewProvider>("local");
  const [reviewerProvider,setReviewerProvider]=useState<ReviewProvider>("local");
  const [reviewerModel,setReviewer]=useState("");
  const [plannerPort,setPlannerPort]=useState("1234");
  const [reviewerPort,setReviewerPort]=useState("1234");
  const [busy,setBusy]=useState(false);
  const [result,setResult]=useState<{value:Envelope<unknown>;parsed:Awaited<ReturnType<typeof parseConsilium>>;topTier:boolean}|null>(null);
  const supported=!engine.loading&&!engine.offline&&["report.agent_consensus.v1","report.agent_typed_context.v1","report.agent_snapshot_bound.v1"].every(f=>engineFeatureState(engine.status,f)==="supported");
  const cloudSupported=supported&&engineFeatureState(engine.status,"report.agent_cloud_adapters.v1")==="supported";
  const topTier=supported&&engineFeatureState(engine.status,"report.agent_top_tier.v1")==="supported";
  const cloud=plannerProvider!=="local"||reviewerProvider!=="local";
  const models={plannerModel,reviewerModel,plannerProvider,reviewerProvider,...(topTier?{requireTopTier:true}:{}),
    plannerPort:plannerProvider==="local"?Number(plannerPort):1234,reviewerPort:reviewerProvider==="local"?Number(reviewerPort):1234};
  const valid=validReviewAgents(models)&&(!cloud||cloudSupported)&&
    (plannerProvider!=="local"||/^[1-9][0-9]{0,4}$/.test(plannerPort))&&
    (reviewerProvider!=="local"||/^[1-9][0-9]{0,4}$/.test(reviewerPort));
  const enabled=supported&&!locked&&!busy&&valid&&catalogue.candidates.length>0&&catalogue.omitted===0&&engine.status?.configPath===workspace;
  const visible=supported&&(!cloud||cloudSupported)&&engine.status?.configPath===workspace&&result?.topTier===topTier?result:null;
  const attempts=visible&&!visible.value.ok?parseReviewAttempts(visible.value.error.detail?.review_attempts,models):null;
  async function run(){
    if(!enabled)return;
    setBusy(true);onBusy(true);setResult(null);
    try{
      const value=await cliRun("agent_consilium",{configPath:workspace,args:{...request,...models,
        expectedGraphSha256:catalogue.graphSha,expectedCatalogueSha256:catalogue.catalogueSha}});
      const parsed=value.ok?await parseConsilium(value.data,value.meta,catalogue,models):null;
      setResult({value,parsed,topTier});
    }finally{setBusy(false);onBusy(false);}
  }
  return <section className="diagnostics-section">
    <h4>{t("diagnostics.consilium.title")}</h4>
    <p className="muted small">{t("diagnostics.consilium.hint")}</p>
    {!supported&&<Notice variant="info">{t("diagnostics.consilium.unavailable")}</Notice>}
    {cloudSupported&&<Field id="consilium-planner-provider" label={t("diagnostics.consilium.plannerProvider")}>
      <select id="consilium-planner-provider" value={plannerProvider} disabled={locked||busy} onChange={e=>{
        const v=e.target.value as ReviewProvider;if(PROVIDERS.includes(v)){setPlannerProvider(v);setResult(null);}
      }}>{PROVIDERS.map(p=><option key={p} value={p}>{p}</option>)}</select>
    </Field>}
    <Field id="consilium-planner" label={t("diagnostics.consilium.planner")} required>
      <Input id="consilium-planner" maxLength={128} value={plannerModel} disabled={!supported||locked||busy}
        onChange={e=>{setPlanner(e.target.value);setResult(null);}}/>
    </Field>
    {plannerProvider==="local"&&<Field id="consilium-planner-port" label={t("diagnostics.consilium.port")}>
      <Input id="consilium-planner-port" inputMode="numeric" maxLength={5} value={plannerPort} disabled={!supported||locked||busy}
        onChange={e=>{setPlannerPort(e.target.value);setResult(null);}}/>
    </Field>}
    {cloudSupported&&<Field id="consilium-reviewer-provider" label={t("diagnostics.consilium.reviewerProvider")}>
      <select id="consilium-reviewer-provider" value={reviewerProvider} disabled={locked||busy} onChange={e=>{
        const v=e.target.value as ReviewProvider;if(PROVIDERS.includes(v)){setReviewerProvider(v);setResult(null);}
      }}>{PROVIDERS.map(p=><option key={p} value={p}>{p}</option>)}</select>
    </Field>}
    <Field id="consilium-reviewer" label={t("diagnostics.consilium.reviewer")} required>
      <Input id="consilium-reviewer" maxLength={128} value={reviewerModel} disabled={!supported||locked||busy}
        onChange={e=>{setReviewer(e.target.value);setResult(null);}}/>
    </Field>
    {reviewerProvider==="local"&&<Field id="consilium-reviewer-port" label={t("diagnostics.consilium.port")}>
      <Input id="consilium-reviewer-port" inputMode="numeric" maxLength={5} value={reviewerPort} disabled={!supported||locked||busy}
        onChange={e=>{setReviewerPort(e.target.value);setResult(null);}}/>
    </Field>}
    {cloud&&<Notice variant="info">{t("diagnostics.consilium.cloudHint")}</Notice>}
    {topTier&&<Notice variant="info">{t("diagnostics.consilium.topTier")}</Notice>}
    <Button type="button" variant="secondary" disabled={!enabled} loading={busy} onClick={()=>void run()}>{t(cloud?"diagnostics.consilium.cloudRun":"diagnostics.consilium.run")}</Button>
    {visible&&!visible.value.ok&&<>
      <Notice variant="error">{visible.value.error.code}: {visible.value.error.message}</Notice>
      {attempts?<div>
        <p>{t("diagnostics.consilium.attempts")}: {attempts.started}/2</p>
        <p>{t("diagnostics.consilium.cloudAttempts")}: {attempts.cloud}</p>
        <p>{t("diagnostics.consilium.validatedResponses")}: {attempts.validated}/{attempts.started}</p>
        <p>{t("diagnostics.consilium.validatedTokens")}: {attempts.totals.total_tokens}</p>
        {!attempts.allValidated&&<Notice variant="info">{t("diagnostics.consilium.incompleteUsage")}</Notice>}
        {attempts.possible&&<Notice variant="info">{t("diagnostics.consilium.possibleBilling")}</Notice>}
      </div>:cloud&&visible.value.error.code!=="CANCELLED"&&<Notice variant="info">{t("diagnostics.consilium.unknownAttempts")}</Notice>}
    </>}
    {visible?.value.ok&&!visible.parsed&&<Notice variant="error">{t("diagnostics.plan.mismatch")}</Notice>}
    {visible?.value.ok&&visible.parsed&&<>
      <Notice variant="info">{t("diagnostics.consilium.noExecution")}</Notice>
      {visible.value.meta.truncated!==false&&<Notice variant="info">{t("diagnostics.aeo.partial")}</Notice>}
      <p>{t("diagnostics.consilium.status")}: {visible.parsed.status}</p>
      <p>{t("diagnostics.consilium.tokens")}: {visible.parsed.total.total_tokens}</p>
      {visible.parsed.coverage&&<p>{t("diagnostics.consilium.coverage")}: {visible.parsed.coverage.required.length-visible.parsed.coverage.missing.length}/{visible.parsed.coverage.required.length}</p>}
      {visible.parsed.agents.map(a=><p key={a.role}>{a.role}: {a.provider} / {a.model} · {a.usage.total_tokens}</p>)}
      <div className="table-wrap"><table className="table"><thead><tr>
        <th>{t("diagnostics.plan.title")}</th><th>{t("diagnostics.consilium.planner")}</th>
        <th>{t("diagnostics.consilium.reviewer")}</th><th>{t("diagnostics.consilium.status")}</th>
      </tr></thead><tbody>{catalogue.candidates.map(c=><tr key={c.id}>
        <td><Button type="button" variant="secondary" onClick={()=>onSelect(c.target)}>{c.kind}: {c.label}</Button></td>
        {visible.parsed!.agents.map(a=><td key={a.role}>{a.selected.includes(c.id)?"✓":"—"}</td>)}
        <td>{(visible.parsed!.gap.includes(c.id)||visible.parsed!.coverage?.missing.includes(c.id))?t("diagnostics.consilium.gap"):visible.parsed!.common.includes(c.id)?t("diagnostics.consilium.common"):visible.parsed!.disputed.includes(c.id)?t("diagnostics.consilium.disputed"):"—"}</td>
      </tr>)}</tbody></table></div>
    </>}
  </section>;
});
