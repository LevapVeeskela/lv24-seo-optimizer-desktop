import { useState } from "react";
import { observer } from "mobx-react-lite";
import { useRootStore } from "@/app/providers/StoreProvider";
import { engineFeatureState } from "@/entities/engine/model/types";
import { cliRun,type Envelope } from "@/shared/cli";
import { pickDirectory } from "@/shared/desktop/dialog";
import { useI18n } from "@/shared/i18n";
import { Button } from "@/shared/ui/Button";
import { Field } from "@/shared/ui/Field";
import { Input } from "@/shared/ui/Input";
import { Notice } from "@/shared/ui/Notice";
import { parseAnnReceipt,parseKnowledge,type KnowledgeMode } from "../model/knowledgeSearch";

export const KnowledgeSearchPanel=observer(function KnowledgeSearchPanel(){
  const {t}=useI18n();
  const {engine}=useRootStore();
  const [dir,setDir]=useState("");
  const [name,setName]=useState("manifest.json");
  const [hash,setHash]=useState("");
  const [query,setQuery]=useState("");
  const [mode,setMode]=useState<KnowledgeMode>("lexical");
  const [model,setModel]=useState("");
  const [port,setPort]=useState("1234");
  const [busy,setBusy]=useState(false);
  const [persistent,setPersistent]=useState(false);
  const [annName,setAnnName]=useState("ann-index.json");
  const [annHash,setAnnHash]=useState("");
  const [build,setBuild]=useState<{key:string;value:Envelope<unknown>;created:boolean;expected?:string}|null>(null);
  const [pickError,setPickError]=useState(false);
  const [result,setResult]=useState<{key:string;value:Envelope<unknown>}|null>(null);
  const feature=(f:string)=>!engine.loading&&!engine.offline&&engineFeatureState(engine.status,f)==="supported";
  const lexical=feature("report.multi_graph_lexical.v1");
  const semantic=lexical&&feature("report.multi_graph_semantic.v1");
  const ann=semantic&&feature("report.multi_graph_cache.v1")&&feature("report.multi_graph_ann.v1");
  const artifact=ann&&feature("report.multi_graph_ann_artifact.v1");
  const ready=mode==="lexical"?lexical:mode==="ann"?(ann&&(!persistent||artifact)):semantic;
  const fileName=(v:string)=>/^[a-zA-Z0-9][a-zA-Z0-9_-]{0,80}\.json$/.test(v);
  const digest=(v:string)=>/^[a-f0-9]{64}$/.test(v);
  const modelValid=/^[a-zA-Z0-9][a-zA-Z0-9._:/-]{0,127}$/.test(model);
  const buildArgs={knowledgeDir:dir,manifestName:name,manifestSha256:hash,annName,embeddingModel:model};
  const buildKey=JSON.stringify(buildArgs);
  const buildValid=artifact&&!!dir&&fileName(name)&&digest(hash)&&fileName(annName)&&annName.toLowerCase()!==name.toLowerCase()&&modelValid;
  const buildEnvelope=build?.key===buildKey?build.value:null;
  const receipt=buildEnvelope?.ok&&build?parseAnnReceipt(buildEnvelope.data,buildEnvelope.meta,hash,model,build.created,build.expected):null;
  const valid=!!dir&&/^[a-zA-Z0-9][a-zA-Z0-9_-]{0,80}\.json$/.test(name)&&/^[a-f0-9]{64}$/.test(hash)&&
    query.trim().length>0&&Array.from(query).length<=400&&!/[\x00-\x1f\x7f-\x9f]/.test(query)&&
    (mode!=="ann"||!persistent||(fileName(annName)&&digest(annHash)&&annName.toLowerCase()!==name.toLowerCase()))&&
    (mode==="lexical"||(/^[a-zA-Z0-9][a-zA-Z0-9._:/-]{0,127}$/.test(model)&&/^[1-9][0-9]{0,4}$/.test(port)&&Number(port)<=65535));
  const args={knowledgeDir:dir,manifestName:name,manifestSha256:hash,knowledgeQuery:query,knowledgeMode:mode,
    ...(mode==="lexical"?{}:{embeddingModel:model,embeddingPort:Number(port)}),
    ...(mode==="ann"&&persistent?{annName,annSha256:annHash}:{})};
  const key=JSON.stringify(args);
  const envelope=ready&&result?.key===key?result.value:null;
  const parsed=envelope?.ok?parseKnowledge(envelope.data,envelope.meta,hash,mode,model,mode==="ann"&&persistent?annHash:undefined):null;
  async function buildIndex(create:boolean){
    if(!buildValid||busy||(create&&(!receipt||receipt.created)))return;
    const expected=create?receipt?.sha:undefined;
    setBusy(true);setBuild(null);setResult(null);
    try{
      const value=await cliRun(create?"knowledge_ann_create":"knowledge_ann_preview",{args:{...buildArgs,...(expected?{annSha256:expected}:{})}});
      setBuild({key:buildKey,value,created:create,expected});
      if(create&&value.ok&&parseAnnReceipt(value.data,value.meta,hash,model,true,expected)){setAnnHash(expected??"");setPersistent(true);}
    }finally{setBusy(false);}
  }
  async function pick(){
    if(!lexical||busy)return;
    setBusy(true);setPickError(false);
    try{const p=await pickDirectory();if(p){setDir(p);setResult(null);setBuild(null);setAnnHash("");}}catch{setPickError(true);}finally{setBusy(false);}
  }
  async function run(){
    if(!ready||busy||!valid)return;
    setBusy(true);setResult(null);
    try{const value=await cliRun("knowledge_search",{args});setResult({key,value});}finally{setBusy(false);}
  }
  return <section className="diagnostics-section">
    <h3>{t("diagnostics.knowledge.title")}</h3>
    <p className="muted small">{t("diagnostics.knowledge.hint")}</p>
    {!ready&&<Notice variant="info">{t("diagnostics.knowledge.unavailable")}</Notice>}
    {pickError&&<Notice variant="error">{t("diagnostics.experiment.pickError")}</Notice>}
    <form onSubmit={e=>{e.preventDefault();void run();}}>
      <Field id="knowledge-dir" label={t("diagnostics.knowledge.dir")}>
        <Input id="knowledge-dir" value={dir} readOnly/>
        <Button type="button" variant="secondary" disabled={!lexical||busy} onClick={()=>void pick()}>{t("diagnostics.knowledge.pick")}</Button>
      </Field>
      <Field id="knowledge-manifest" label={t("diagnostics.knowledge.manifest")} required>
        <Input id="knowledge-manifest" value={name} maxLength={86} disabled={!lexical||busy} onChange={e=>{setName(e.target.value);setResult(null);setBuild(null);setAnnHash("");}}/>
      </Field>
      <Field id="knowledge-sha" label="Manifest SHA-256" required>
        <Input id="knowledge-sha" value={hash} maxLength={64} disabled={!lexical||busy} onChange={e=>{setHash(e.target.value);setResult(null);setBuild(null);setAnnHash("");}}/>
      </Field>
      <Field id="knowledge-query" label={t("diagnostics.knowledge.query")} required>
        <Input id="knowledge-query" value={query} maxLength={400} disabled={!lexical||busy} onChange={e=>{setQuery(e.target.value);setResult(null);}}/>
      </Field>
      <Field id="knowledge-mode" label={t("diagnostics.knowledge.mode")}>
        <select id="knowledge-mode" value={mode} disabled={!lexical||busy} onChange={e=>{
          const m=e.target.value;if(m==="lexical"||(semantic&&(m==="cosine"||m==="hybrid"))||(ann&&m==="ann")){setMode(m);setResult(null);}
        }}>
          <option value="lexical">BM25</option><option value="cosine" disabled={!semantic}>Cosine</option>
          <option value="hybrid" disabled={!semantic}>RRF</option><option value="ann" disabled={!ann}>ANN (64)</option>
        </select>
      </Field>
      {mode!=="lexical"&&<>
        <Notice variant="info">{t("diagnostics.knowledge.local")}</Notice>
        <Field id="knowledge-model" label={t("diagnostics.knowledge.model")} required>
          <Input id="knowledge-model" value={model} maxLength={128} disabled={!ready||busy} onChange={e=>{setModel(e.target.value);setResult(null);setBuild(null);setAnnHash("");}}/>
        </Field>
        <Field id="knowledge-port" label={t("diagnostics.knowledge.port")}>
          <Input id="knowledge-port" value={port} inputMode="numeric" maxLength={5} disabled={!ready||busy} onChange={e=>{setPort(e.target.value);setResult(null);}}/>
        </Field>
      </>}
      {mode==="ann"&&artifact&&<>
        <Field id="ann-name" label={t("diagnostics.knowledge.annName")}>
          <Input id="ann-name" value={annName} maxLength={86} disabled={busy} onChange={e=>{setAnnName(e.target.value);setAnnHash("");setBuild(null);setResult(null);}}/>
        </Field>
        <Notice variant="info">{t("diagnostics.knowledge.annHint")}</Notice>
        <Button type="button" variant="secondary" disabled={!buildValid||busy} onClick={()=>void buildIndex(false)}>{t("diagnostics.knowledge.annPreview")}</Button>
        {buildEnvelope&&!buildEnvelope.ok&&<Notice variant="error">{buildEnvelope.error.code}: {buildEnvelope.error.message}</Notice>}
        {buildEnvelope?.ok&&!receipt&&<Notice variant="error">{t("diagnostics.aeo.invalid")}</Notice>}
        {receipt&&<>
          <p>{receipt.created?t("diagnostics.knowledge.annCreated"):t("diagnostics.knowledge.annPreview")} · {receipt.nodes} · {receipt.bytes} B</p>
          <p><code>{receipt.sha}</code></p>
          {buildEnvelope?.meta.truncated!==false&&<Notice variant="info">{t("diagnostics.aeo.partial")}</Notice>}
          {Array.isArray(buildEnvelope?.meta.limitations)&&<ul className="report-notes">{buildEnvelope.meta.limitations.filter((v):v is string=>typeof v==="string").map((v,i)=><li key={i}>{v}</li>)}</ul>}
          {!receipt.created&&<Button type="button" disabled={!buildValid||busy} onClick={()=>void buildIndex(true)}>{t("diagnostics.knowledge.annCreate")}</Button>}
        </>}
        <label><input type="checkbox" checked={persistent} disabled={busy} onChange={e=>{setPersistent(e.target.checked);setResult(null);}}/> {t("diagnostics.knowledge.annUse")}</label>
        {persistent&&<Field id="ann-sha" label="ANN SHA-256" required>
          <Input id="ann-sha" value={annHash} maxLength={64} disabled={busy} onChange={e=>{setAnnHash(e.target.value);setResult(null);}}/>
        </Field>}
      </>}
      <Button type="submit" loading={busy} disabled={!ready||!valid}>{t("diagnostics.knowledge.run")}</Button>
    </form>
    {envelope&&!envelope.ok&&<Notice variant="error">{envelope.error.code}: {envelope.error.message}</Notice>}
    {envelope?.ok&&!parsed&&<Notice variant="error">{t("diagnostics.aeo.invalid")}</Notice>}
    {envelope?.ok&&parsed&&<>
      <Notice variant="info">{t("diagnostics.knowledge.scope")}</Notice>
      {envelope.meta.truncated!==false&&<Notice variant="info">{t("diagnostics.aeo.partial")}</Notice>}
      {parsed.approximate&&<Notice variant="info">{t("diagnostics.knowledge.approximate")}</Notice>}
      <p>{t("diagnostics.knowledge.results")}: {parsed.hits.length}/{parsed.total} · {t("diagnostics.graph.nodes")}: {parsed.nodes} · {t("diagnostics.knowledge.requests")}: {parsed.requests}</p>
      {parsed.graphs.map(([id,g])=><p key={id}><code>{id}</code> · {g.nodes}{g.partial?" · partial":""}</p>)}
      {parsed.hits.map((h,i)=><details key={h.key}><summary>{i+1}. {h.type}: {h.label}</summary>
        <p>{h.rule}</p><p><code>{h.graph}</code></p><p><code>{h.id}</code></p>
        <h4>{t("diagnostics.graph.edges")} ({h.edges.length}/{h.incident})</h4>
        <ul>{h.edges.map(e=><li key={e.id}>{e.type}: <code>{e.other}</code> ({e.provenance})</li>)}</ul>
      </details>)}
      {Array.isArray(envelope.meta.limitations)&&<ul className="report-notes">{envelope.meta.limitations.filter((v):v is string=>typeof v==="string").map((v,i)=><li key={i}>{v}</li>)}</ul>}
    </>}
  </section>;
});
