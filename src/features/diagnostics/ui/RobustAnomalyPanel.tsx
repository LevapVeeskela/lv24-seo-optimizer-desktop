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
import { parseRobustAnomalies, type AnomalyRow } from "../model/robustAnomalies";

const isId = (v: string) => /^[a-f0-9]{64}$/.test(v);

export const RobustAnomalyPanel = observer(function RobustAnomalyPanel() {
  const { t } = useI18n();
  const { engine } = useRootStore();
  const configPath = engine.status?.configPath;
  const [previous, setPrevious] = useState("");
  const [current, setCurrent] = useState("");
  const [trend, setTrend] = useState(false);
  const [loading, setLoading] = useState(false);
  const [result, setResult] = useState<{ workspace: string; value: Envelope<unknown> } | null>(null);
  const supported = !engine.loading && !engine.offline &&
    engineFeatureState(engine.status, "report.weekly_anomaly.v1") === "supported";
  const envelope = supported && result?.workspace === configPath ? result?.value : null;
  const evidence = envelope?.ok ? parseRobustAnomalies(envelope.data, trend, previous, current) : null;
  const valid = isId(previous) && isId(current) && previous !== current;
  async function run() {
    if (!supported || !configPath || !valid || loading) return;
    setLoading(true); setResult(null);
    try {
      const value = await cliRun("robust_anomalies", {
        configPath, args: { previousCollection: previous, currentCollection: current, anomalyTrend: trend }
      });
      setResult({ workspace: configPath, value });
    } finally { setLoading(false); }
  }
  function table(rows: AnomalyRow[]) {
    return <div className="table-wrap"><table className="table"><thead><tr>
      <th>{t("diagnostics.anomaly.period")}</th><th>{t("diagnostics.anomaly.metric")}</th>
      <th>{t("diagnostics.anomaly.observed")}</th><th>{t("diagnostics.anomaly.expected")}</th>
      <th>{t("diagnostics.anomaly.status")}</th>
    </tr></thead><tbody>{rows.map(row => <tr key={row.period + row.metric}>
      <td>{row.period}</td><td>{row.metric}</td><td>{row.observed ?? "—"}</td>
      <td>{row.expected === null ? "—" : row.expected.toFixed(2)}</td><td>{row.state}</td>
    </tr>)}</tbody></table></div>;
  }
  return <section className="diagnostics-section">
    <h3>{t("diagnostics.anomaly.title")}</h3>
    <p className="muted small">{t("diagnostics.anomaly.hint")}</p>
    {!supported && <Notice variant="info">{t("diagnostics.anomaly.unavailable")}</Notice>}
    <form onSubmit={e => { e.preventDefault(); void run(); }}>
      <Field id="anomaly-previous" label={t("diagnostics.anomaly.previous")} required>
        <Input id="anomaly-previous" required maxLength={64} pattern="[a-f0-9]{64}" value={previous}
          disabled={loading || !supported} onChange={e => { setPrevious(e.target.value); setResult(null); }} />
      </Field>
      <Field id="anomaly-current" label={t("diagnostics.anomaly.current")} required>
        <Input id="anomaly-current" required maxLength={64} pattern="[a-f0-9]{64}" value={current}
          disabled={loading || !supported} onChange={e => { setCurrent(e.target.value); setResult(null); }} />
      </Field>
      <label><input type="checkbox" checked={trend} disabled={loading || !supported}
        onChange={e => { setTrend(e.target.checked); setResult(null); }} /> {t("diagnostics.anomaly.trend")}</label>
      <Button type="submit" loading={loading} disabled={!supported || !configPath || !valid}>{t("diagnostics.anomaly.run")}</Button>
    </form>
    {envelope && !envelope.ok && <Notice variant="error">{envelope.error.code}: {envelope.error.message}</Notice>}
    {envelope?.ok && !evidence && <Notice variant="error">{t("diagnostics.aeo.invalid")}</Notice>}
    {envelope?.ok && evidence && <>
      <Notice variant="info">{t("diagnostics.anomaly.experimental")}</Notice>
      {envelope.meta.truncated !== false && <Notice variant="info">{t("diagnostics.aeo.partial")}</Notice>}
      <h4>{t("diagnostics.anomaly.daily")} ({evidence.scored}/14; {t("diagnostics.anomaly.alerts")}: {evidence.alerts})</h4>
      {table(evidence.daily)}
      <h4>{t("diagnostics.anomaly.weekly")} ({evidence.weeklyScored}/2; {t("diagnostics.anomaly.alerts")}: {evidence.weeklyAlerts})</h4>
      {table(evidence.weekly)}
      {Array.isArray(envelope.meta.limitations) && <ul className="report-notes">{envelope.meta.limitations.filter((v): v is string => typeof v === "string").map((v,i) => <li key={i}>{v}</li>)}</ul>}
      {envelope.warnings.length > 0 && <ul>{envelope.warnings.map((v,i) => <li key={i}>{v}</li>)}</ul>}
    </>}
  </section>;
});
