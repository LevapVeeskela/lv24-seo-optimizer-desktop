import {useState} from "react";
import {invoke} from "@tauri-apps/api/core";
import {useI18n} from "@/shared/i18n";
import {Field} from "@/shared/ui/Field";
import {Input} from "@/shared/ui/Input";
import {Button} from "@/shared/ui/Button";
import {Notice} from "@/shared/ui/Notice";
import {buildProtocolDraft,draftIdentity,matchesDraftReceipt,validDraftStart,WINDOWS,type DraftFields} from "../model/experimentDraft";
interface Props {archive:string;busy:boolean;setBusy:(value:boolean)=>void;onSaved:(name:string,sha:string)=>void}
export function ExperimentDraftPanel({archive,busy,setBusy,onSaved}:Props){
  const {t}=useI18n();
  const [fields,setFields]=useState<DraftFields>({hypothesis:"",dataset:"",start:"",days:7,mde:"",pretrend:"",pairs:""});
  const [preview,setPreview]=useState<{content:string;identity:Awaited<ReturnType<typeof draftIdentity>>}|null>(null);
  const [error,setError]=useState(false);
  const [saved,setSaved]=useState(false);
  const content=buildProtocolDraft(fields);
  const dateError=fields.start!==""&&!validDraftStart(fields.start)?t("diagnostics.experiment.draftStartError"):undefined;
  function update<K extends keyof DraftFields>(key:K,value:DraftFields[K]){
    setFields(old=>({...old,[key]:value}));setPreview(null);setError(false);setSaved(false);
  }
  async function prepare(){
    if(!content||!archive||busy)return;
    setBusy(true);setError(false);setSaved(false);
    try{setPreview({content,identity:await draftIdentity(content)});}
    catch{setError(true);setPreview(null);}finally{setBusy(false);}
  }
  async function save(){
    if(!preview||preview.content!==content||!archive||busy||saved)return;
    setBusy(true);setError(false);
    try{
      const receipt=await invoke<unknown>("save_experiment_draft",{archive,content:preview.content,expectedSha256:preview.identity.sha256});
      if(!matchesDraftReceipt(receipt,preview.identity))throw Error("invalid draft receipt");
      setSaved(true);onSaved(preview.identity.name,preview.identity.sha256);
    }catch{setError(true);}finally{setBusy(false);}
  }
  return <section className="diagnostics-section">
    <h4>{t("diagnostics.experiment.draftTitle")}</h4>
    <Notice variant="info">{t("diagnostics.experiment.draftHint")}</Notice>
    <Field id="draft-hypothesis" label={t("diagnostics.experiment.hypothesis")}>
      <Input id="draft-hypothesis" value={fields.hypothesis} maxLength={2000} disabled={busy} onChange={e=>update("hypothesis",e.target.value)}/>
    </Field>
    <Field id="draft-dataset" label={t("diagnostics.experiment.dataset")}>
      <Input id="draft-dataset" value={fields.dataset} maxLength={64} disabled={busy} onChange={e=>update("dataset",e.target.value)}/>
    </Field>
    <Field id="draft-start" label={t("diagnostics.experiment.draftStart")} hint="YYYY-MM-DD" error={dateError}>
      <Input id="draft-start" type="text" placeholder="YYYY-MM-DD" maxLength={10} autoComplete="off"
        aria-invalid={!!dateError} aria-describedby={dateError?"draft-start-hint draft-start-error":"draft-start-hint"}
        value={fields.start} disabled={busy} onChange={e=>update("start",e.target.value)}/>
    </Field>
    <Field id="draft-days" label={t("diagnostics.experiment.window")}>
      <select id="draft-days" value={fields.days} disabled={busy} onChange={e=>update("days",Number(e.target.value))}>
        {WINDOWS.map(d=><option key={d} value={d}>{d}</option>)}
      </select>
    </Field>
    <Field id="draft-mde" label="MDE (clicks/page/day)">
      <Input id="draft-mde" inputMode="decimal" value={fields.mde} disabled={busy} onChange={e=>update("mde",e.target.value)}/>
    </Field>
    <Field id="draft-pretrend" label={t("diagnostics.experiment.draftPretrend")}>
      <Input id="draft-pretrend" inputMode="decimal" value={fields.pretrend} disabled={busy} onChange={e=>update("pretrend",e.target.value)}/>
    </Field>
    <Field id="draft-pairs" label={t("diagnostics.experiment.draftPairs")}>
      <textarea id="draft-pairs" rows={6} value={fields.pairs} maxLength={1900000} disabled={busy} onChange={e=>update("pairs",e.target.value)}/>
    </Field>
    <Button type="button" variant="secondary" disabled={!archive||!content||busy} onClick={()=>void prepare()}>{t("diagnostics.experiment.draftPreview")}</Button>
    {error&&<Notice variant="error">{t("diagnostics.experiment.draftError")}</Notice>}
    {preview&&preview.content===content&&<>
      <p><code>{preview.identity.name}</code></p>
      <pre style={{maxHeight:"16rem",overflow:"auto",whiteSpace:"pre-wrap"}}>{preview.content}</pre>
      <Button type="button" disabled={busy||saved} onClick={()=>void save()}>{t("diagnostics.experiment.draftSave")}</Button>
    </>}
    {saved&&<Notice variant="info">{t("diagnostics.experiment.draftSaved")}</Notice>}
  </section>;
}
