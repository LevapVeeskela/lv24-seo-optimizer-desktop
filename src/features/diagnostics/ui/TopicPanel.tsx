import { useState } from "react";
import { observer } from "mobx-react-lite";
import { invoke } from "@tauri-apps/api/core";
import { useRootStore } from "@/app/providers/StoreProvider";
import { cliRun, type Envelope } from "@/shared/cli";
import { useI18n } from "@/shared/i18n";
import { Button } from "@/shared/ui/Button";
import { Notice } from "@/shared/ui/Notice";
import { parseTopics } from "../model/topicEvidence";

export const TopicPanel = observer(function TopicPanel() {
  const {t} = useI18n();
  const {engine} = useRootStore();
  const [file,setFile] = useState<string|null>(null);
  const [busy,setBusy] = useState(false);
  const [error,setError] = useState<string|null>(null);
  const [result,setResult] = useState<Envelope<unknown>|null>(null);
  const evidence = result?.ok ? parseTopics(result.data) : null;
  const ready = !engine.offline && !engine.loading && engine.status?.engine?.compatible === true;
  async function pick() {
    if (busy) return;
    setBusy(true); setError(null);
    try {
      const chosen = await invoke<string|null>("pick_topic_manifest");
      if (chosen !== null) { setFile(chosen); setResult(null); }
    } catch (e) { setError(String(e)); }
    finally {setBusy(false);}
  }
  async function run() {
    if (!file || !ready || busy) return;
    setBusy(true); setError(null); setResult(null);
    try {setResult(await cliRun("geo_topics",{args:{file}}));}
    catch(e) {setError(String(e));}
    finally {setBusy(false);}
  }
  return <section className="diagnostics-section">
    <h3>{t("diagnostics.topics.title")}</h3>
    <p className="muted small">{t("diagnostics.topics.hint")}</p>
    <div className="row">
      <Button type="button" disabled={busy} onClick={() => void pick()}>{t("diagnostics.topics.pick")}</Button>
      <Button type="button" loading={busy} disabled={!file || !ready || busy} onClick={() => void run()}>{t("diagnostics.topics.run")}</Button>
    </div>
    {file && <p className="small"><code>{file}</code></p>}
    {error && <Notice variant="error">{error}</Notice>}
    {result && !result.ok && <Notice variant="error">{result.error.code}: {result.error.message}</Notice>}
    {result?.ok && !evidence && <Notice variant="error">{t("diagnostics.aeo.invalid")}</Notice>}
    {result?.ok && evidence && <>
      <p><code>{evidence.origin}</code></p>
      <Notice variant="info">{t(evidence.profile === "supplied_embedding_topics_v2" ? "diagnostics.topics.embedding" : "diagnostics.topics.lexical")}</Notice>
      {evidence.embedding_model && <p><code>{evidence.embedding_model}</code> · {evidence.embedding_dimensions} {t("diagnostics.topics.dimensions")}</p>}
      {result.meta.truncated !== false && <Notice variant="info">{t("diagnostics.aeo.partial")}</Notice>}
      <dl>
        <dt>{t("diagnostics.topics.pages")}</dt><dd>{evidence.counts.pages}</dd>
        <dt>{t("diagnostics.topics.own")}</dt><dd>{evidence.counts.own_pages}</dd>
        <dt>{t("diagnostics.topics.unknown")}</dt><dd>{evidence.counts.unknown_sources}</dd>
        <dt>{t("diagnostics.topics.unassigned")}</dt><dd>{evidence.unassigned.length}</dd>
        {evidence.unknown_embedding_sources && <><dt>{t("diagnostics.topics.unknownEmbeddings")}</dt><dd>{evidence.unknown_embedding_sources.length}</dd></>}
      </dl>
      <h4>{t("diagnostics.topics.clusters")} ({evidence.cluster_candidates.length}/{evidence.counts.cluster_candidates})</h4>
      {evidence.cluster_candidates.length === 0 && <p>{t("diagnostics.topics.empty")}</p>}
      {evidence.cluster_candidates.map((cluster,i) => <article key={i}>
        <p><strong>{i+1}.</strong> {"shared_tokens" in cluster ? cluster.shared_tokens.join(" · ") : `cosine ≥ ${cluster.min_pair_cosine}`}</p>
        <ul>{cluster.pages.map(page => <li key={page}>{page}</li>)}</ul>
      </article>)}
      <h4>{t("diagnostics.topics.gaps")} ({evidence.gap_candidates.length}/{evidence.counts.gap_candidates})</h4>
      <p className="muted small">{t("diagnostics.topics.gapHint")}</p>
      {evidence.gap_candidates.length === 0 && <p>{t("diagnostics.topics.empty")}</p>}
      <div className="table-wrap"><table className="table"><thead><tr><th>{t("diagnostics.topics.phrase")}</th><th>{t("diagnostics.topics.competitors")}</th><th>{t("diagnostics.topics.ownState")}</th></tr></thead>
        <tbody>{evidence.gap_candidates.map((gap,i) => <tr key={i}><td>{gap.heading_phrase}</td><td>{gap.competitor_page_count}<ul>{gap.example_pages.map(page => <li key={page}>{page}</li>)}</ul></td><td>{t(gap.own_state === "unknown" ? "diagnostics.topics.unknownState" : "diagnostics.topics.notObserved")}</td></tr>)}</tbody></table></div>
      {Array.isArray(result.meta.limitations) && <ul className="report-notes">{result.meta.limitations.filter((v):v is string => typeof v === "string").map((v,i)=><li key={i}>{v}</li>)}</ul>}
      {result.warnings.length>0 && <ul>{result.warnings.map((v,i)=><li key={i}>{v}</li>)}</ul>}
    </>}
  </section>;
});
