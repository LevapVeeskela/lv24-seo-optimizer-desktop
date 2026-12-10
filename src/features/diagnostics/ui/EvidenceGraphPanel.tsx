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
import { LocalConsiliumPanel } from "./LocalConsiliumPanel";
import { parseActionCatalogue } from "../model/actionCatalogue";
import { graphUrl, parseEvidenceGraph, type GraphRequest } from "../model/evidenceGraph";

const positive = (v: string) => /^[1-9][0-9]*$/.test(v) && Number.isSafeInteger(Number(v));
export const EvidenceGraphPanel = observer(function EvidenceGraphPanel() {
  const { t } = useI18n();
  const { engine } = useRootStore();
  const workspace = engine.status?.configPath;
  const [previous,setPrevious] = useState("");
  const [current,setCurrent] = useState("");
  const [url,setUrl] = useState("");
  const [depth,setDepth] = useState(1);
  const [loading,setLoading] = useState(false);
  const [selected,setSelected] = useState("");
  const [result,setResult] = useState<{ workspace:string; request:GraphRequest; value:Envelope<unknown> } | null>(null);
  const [plan, setPlan] = useState<{
    source: Envelope<unknown>;
    value: Envelope<unknown>;
    catalogue: Awaited<ReturnType<typeof parseActionCatalogue>>;
  } | null>(null);
  const planSupported = !engine.loading && !engine.offline &&
    engineFeatureState(engine.status,"report.action_plan.v1") === "supported";
  const supported = !engine.loading && !engine.offline &&
    engineFeatureState(engine.status,"report.evidence_graph.v1") === "supported";
  const valid = positive(previous) && positive(current) && previous !== current && !!graphUrl(url);
  const request = {previousRun:Number(previous),currentRun:Number(current),url,graphDepth:depth};
  const shown = supported && result?.workspace === workspace &&
    JSON.stringify(result?.request) === JSON.stringify(request) ? result : null;
  const envelope = shown?.value;
  const graph = envelope?.ok && shown ? parseEvidenceGraph(envelope.data,shown.request) : null;
  const active = graph?.nodes.find(n=>n.id===selected) || graph?.nodes.find(n=>n.id===graph.root);
  const neighbors = active && graph ? graph.edges.filter(e=>e.source===active.id || e.target===active.id) : [];
  const byId = new Map(graph?.nodes.map(n=>[n.id,n]));
  async function run() {
    if (!supported || !workspace || !valid || loading) return;
    setLoading(true); setResult(null); setSelected(""); setPlan(null);
    try {
      const value = await cliRun("evidence_graph",{configPath:workspace,args:request});
      setResult({workspace,request,value});
    } finally {setLoading(false);}
  }
  const visiblePlan = planSupported && graph && plan?.source === envelope ? plan : null;
  async function review() {
    if (!planSupported || !workspace || !valid || loading || !envelope?.ok || !graph || !shown) return;
    setLoading(true); setPlan(null);
    try {
      const value = await cliRun("action_catalogue",{configPath:workspace,args:request});
      const catalogue = value.ok ? await parseActionCatalogue(value.data,envelope.data,
        envelope.meta.truncated,shown.request) : null;
      setPlan({source:envelope,value,catalogue});
    } finally {setLoading(false);}
  }
  return <section className="diagnostics-section">
    <h3>{t("diagnostics.graph.title")}</h3>
    <p className="muted small">{t("diagnostics.graph.hint")}</p>
    {!supported && <Notice variant="info">{t("diagnostics.graph.unavailable")}</Notice>}
    <form onSubmit={e=>{e.preventDefault();void run();}}>
      <Field id="graph-previous" label={t("diagnostics.graph.previous")} required>
        <Input id="graph-previous" required inputMode="numeric" pattern="[1-9][0-9]*" maxLength={16}
          value={previous} disabled={loading||!supported} onChange={e=>{setPrevious(e.target.value);setResult(null);}}/>
      </Field>
      <Field id="graph-current" label={t("diagnostics.graph.current")} required>
        <Input id="graph-current" required inputMode="numeric" pattern="[1-9][0-9]*" maxLength={16}
          value={current} disabled={loading||!supported} onChange={e=>{setCurrent(e.target.value);setResult(null);}}/>
      </Field>
      <Field id="graph-url" label={t("diagnostics.graph.url")} required>
        <Input id="graph-url" required type="url" maxLength={2048} value={url}
          disabled={loading||!supported} onChange={e=>{setUrl(e.target.value);setResult(null);}}/>
      </Field>
      <Field id="graph-depth" label={t("diagnostics.graph.depth")}>
        <select id="graph-depth" value={depth} disabled={loading||!supported}
          onChange={e=>{setDepth(Number(e.target.value));setResult(null);}}>
          {[0,1,2,3].map(n=><option key={n} value={n}>{n}</option>)}
        </select>
      </Field>
      <Button type="submit" loading={loading} disabled={!supported||!workspace||!valid}>{t("diagnostics.graph.run")}</Button>
    </form>
    {envelope && !envelope.ok && <Notice variant="error">{envelope.error.code}: {envelope.error.message}</Notice>}
    {envelope?.ok && !graph && <Notice variant="error">{t("diagnostics.aeo.invalid")}</Notice>}
    {envelope?.ok && graph && active && <>
      <Notice variant="info">{t("diagnostics.graph.scope")}</Notice>
      {envelope.meta.truncated !== false && <Notice variant="info">{t("diagnostics.aeo.partial")}</Notice>}
      <div>
        <h4>{t("diagnostics.plan.title")}</h4>
        <p className="muted small">{t("diagnostics.plan.hint")}</p>
        {!planSupported && <Notice variant="info">{t("diagnostics.plan.unavailable")}</Notice>}
        <Button type="button" variant="secondary" disabled={!planSupported||loading}
          onClick={()=>void review()}>{t("diagnostics.plan.run")}</Button>
        {visiblePlan && !visiblePlan.value.ok && <Notice variant="error">{visiblePlan.value.error.code}: {visiblePlan.value.error.message}</Notice>}
        {visiblePlan?.value.ok && !visiblePlan.catalogue && <Notice variant="error">{t("diagnostics.plan.mismatch")}</Notice>}
        {visiblePlan?.value.ok && visiblePlan.catalogue && <>
          {visiblePlan.value.meta.truncated !== false && <Notice variant="info">{t("diagnostics.aeo.partial")}</Notice>}
          <p>{t("diagnostics.plan.count")}: {visiblePlan.catalogue.candidates.length}/{visiblePlan.catalogue.total} · {t("diagnostics.plan.omitted")}: {visiblePlan.catalogue.omitted}</p>
          <div className="table-wrap"><table className="table"><thead><tr>
            <th>{t("diagnostics.plan.title")}</th><th>{t("diagnostics.graph.node")}</th><th>{t("diagnostics.graph.edges")}</th>
          </tr></thead><tbody>{visiblePlan.catalogue.candidates.map(c=><tr key={c.id}>
            <td>{c.kind}</td><td><Button type="button" variant="secondary" onClick={()=>setSelected(c.target)}>{c.label}</Button></td>
            <td>{c.evidence.length}</td>
          </tr>)}</tbody></table></div>
          <details><summary>{t("diagnostics.plan.digest")}</summary><dl>
            <dt>Graph SHA-256</dt><dd><code>{visiblePlan.catalogue.graphSha}</code></dd>
            <dt>Catalogue SHA-256</dt><dd><code>{visiblePlan.catalogue.catalogueSha}</code></dd>
          </dl></details>
          {visiblePlan.value.meta.truncated === false && envelope.meta.truncated === false && workspace &&
            <LocalConsiliumPanel key={workspace+":"+visiblePlan.catalogue.catalogueSha}
              catalogue={visiblePlan.catalogue} request={request} workspace={workspace}
              locked={loading} onSelect={setSelected} onBusy={setLoading}/>}
        </>}
      </div>
      <p>{t("diagnostics.graph.nodes")}: {graph.nodes.length} · {t("diagnostics.graph.edges")}: {graph.edges.length}</p>
      <dl>{Object.entries(graph.typeCounts).map(([k,v])=><div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}</dl>
      <Field id="graph-node" label={t("diagnostics.graph.node")}>
        <select id="graph-node" value={active.id} onChange={e=>setSelected(e.target.value)}>
          {graph.nodes.map(n=><option key={n.id} value={n.id}>{n.type}: {n.label}</option>)}
        </select>
      </Field>
      <h4>{active.type}: {active.label}</h4>
      <dl>{Object.entries(active.details).map(([k,v])=><div key={k}><dt>{k}</dt><dd>{v===null?"—":String(v)}</dd></div>)}</dl>
      <h4>{t("diagnostics.graph.edges")} ({neighbors.length})</h4>
      <div className="table-wrap"><table className="table"><thead><tr>
        <th>{t("diagnostics.graph.relation")}</th><th>{t("diagnostics.graph.node")}</th>
        <th>{t("diagnostics.graph.provenance")}</th>
      </tr></thead><tbody>{neighbors.map(e=>{
        const outgoing=e.source===active.id;
        const other=byId.get(outgoing?e.target:e.source)!;
        return <tr key={e.id}><td>{outgoing?"→":"←"} {e.type}
          <dl>{Object.entries(e.details).map(([k,v])=><div key={k}><dt>{k}</dt><dd>{v===null?"—":String(v)}</dd></div>)}</dl>
          </td><td><Button type="button" variant="secondary" onClick={()=>setSelected(other.id)}>{other.type}: {other.label}</Button></td>
          <td>{e.provenance}</td></tr>;
      })}</tbody></table></div>
      <dl>{Object.entries(graph.counts).map(([k,v])=><div key={k}><dt>{k}</dt><dd>{String(v)}</dd></div>)}</dl>
      {Array.isArray(envelope.meta.limitations)&&<ul className="report-notes">{envelope.meta.limitations.filter((v):v is string=>typeof v==="string").map((v,i)=><li key={i}>{v}</li>)}</ul>}
      {envelope.warnings.length>0&&<ul>{envelope.warnings.map((v,i)=><li key={i}>{v}</li>)}</ul>}
    </>}
  </section>;
});
