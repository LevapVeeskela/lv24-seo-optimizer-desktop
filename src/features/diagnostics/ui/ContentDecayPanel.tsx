import { useState } from "react";
import { observer } from "mobx-react-lite";
import { useRootStore } from "@/app/providers/StoreProvider";
import { cliRun, type Envelope } from "@/shared/cli";
import { useI18n } from "@/shared/i18n";
import { Button } from "@/shared/ui/Button";
import { Field } from "@/shared/ui/Field";
import { Input } from "@/shared/ui/Input";
import { Notice } from "@/shared/ui/Notice";
import { parseContentDecay } from "../model/contentDecay";
const isId = (v: string) => /^[a-f0-9]{64}$/.test(v);

export const ContentDecayPanel = observer(function ContentDecayPanel() {
  const {t} = useI18n();
  const {engine} = useRootStore();
  const configPath = engine.status?.configPath;
  const [previous, setPrevious] = useState("");
  const [current, setCurrent] = useState("");
  const [loading, setLoading] = useState(false);
  const [result, setResult] = useState<{workspace: string; value: Envelope<unknown>} | null>(null);
  const envelope = result?.workspace === configPath ? result?.value : null;
  const evidence = envelope?.ok ? parseContentDecay(envelope.data) : null;
  const ready = !!configPath && !engine.offline && !engine.loading && engine.status?.engine?.compatible === true;
  const valid = isId(previous) && isId(current) && previous !== current;
  async function run() {
    if (!ready || !configPath || !valid || loading) return;
    setLoading(true); setResult(null);
    try {
      const value = await cliRun("content_decay", {configPath, args: {previousCollection: previous, currentCollection: current}});
      setResult({workspace: configPath, value});
    } finally {setLoading(false);}
  }
  return <section className="diagnostics-section">
    <h3>{t("diagnostics.decay.title")}</h3>
    <p className="muted small">{t("diagnostics.decay.hint")}</p>
    <form onSubmit={e => {e.preventDefault(); void run();}}>
      <Field id="decay-previous" label={t("diagnostics.decay.previous")} required>
        <Input id="decay-previous" required value={previous} maxLength={64} pattern="[a-f0-9]{64}" disabled={loading}
          onChange={e => {setPrevious(e.target.value); setResult(null);}} />
      </Field>
      <Field id="decay-current" label={t("diagnostics.decay.current")} required>
        <Input id="decay-current" required value={current} maxLength={64} pattern="[a-f0-9]{64}" disabled={loading}
          onChange={e => {setCurrent(e.target.value); setResult(null);}} />
      </Field>
      <Button type="submit" loading={loading} disabled={!ready || !valid}>{t("diagnostics.decay.run")}</Button>
    </form>
    {envelope && !envelope.ok && <Notice variant="error">{envelope.error.code}: {envelope.error.message}</Notice>}
    {envelope?.ok && !evidence && <Notice variant="error">{t("diagnostics.aeo.invalid")}</Notice>}
    {envelope?.ok && evidence && <>
      <Notice variant="info">{t("diagnostics.decay.coverage")}</Notice>
      {envelope.meta.truncated !== false && <Notice variant="info">{t("diagnostics.aeo.partial")}</Notice>}
      <dl><dt>{t("diagnostics.decay.matched")}</dt><dd>{evidence.counts.matched}</dd>
      <dt>{t("diagnostics.decay.previousOnly")}</dt><dd>{evidence.counts.previous_only}</dd>
      <dt>{t("diagnostics.decay.currentOnly")}</dt><dd>{evidence.counts.current_only}</dd></dl>
      {evidence.declining_pages.length === 0 && <p>{t("diagnostics.decay.empty")}</p>}
      <div className="table-wrap"><table className="table"><thead><tr>
        <th>URL</th><th>{t("diagnostics.decay.priorClicks")}</th><th>{t("diagnostics.decay.nowClicks")}</th>
        <th>{t("diagnostics.decay.lost")}</th><th>%</th>
      </tr></thead><tbody>{evidence.declining_pages.map(r => <tr key={r.page}><td>{r.page}</td><td>{r.previous_clicks}</td><td>{r.current_clicks}</td><td>{r.lost_clicks}</td><td>{r.click_drop_pct}%</td></tr>)}</tbody></table></div>
      {Array.isArray(envelope.meta.limitations) && <ul className="report-notes">{envelope.meta.limitations.filter((v): v is string => typeof v === "string").map((v,i) => <li key={i}>{v}</li>)}</ul>}
      {envelope.warnings.length > 0 && <ul>{envelope.warnings.map((v,i) => <li key={i}>{v}</li>)}</ul>}
    </>}
  </section>;
});
