import { useState } from "react";
import { observer } from "mobx-react-lite";
import { useRootStore } from "@/app/providers/StoreProvider";
import { cliRun, type Envelope } from "@/shared/cli";
import { useI18n } from "@/shared/i18n";
import { Button } from "@/shared/ui/Button";
import { Field } from "@/shared/ui/Field";
import { Input } from "@/shared/ui/Input";
import { Notice } from "@/shared/ui/Notice";
import { parseGeoPolicy } from "../model/geoPolicy";

export const GeoPolicyPanel = observer(function GeoPolicyPanel() {
  const { t } = useI18n();
  const { engine } = useRootStore();
  const [url, setUrl] = useState("");
  const [loading, setLoading] = useState(false);
  const [result, setResult] = useState<Envelope<unknown> | null>(null);
  const evidence = result?.ok ? parseGeoPolicy(result.data) : null;
  const ready = !engine.offline && !engine.loading && engine.status?.engine?.compatible === true;
  async function run() {
    if (!ready || loading || !url.trim()) return;
    setLoading(true);
    setResult(null);
    try {
      setResult(await cliRun("geo_policy", { args: { url: url.trim() } }));
    } finally { setLoading(false); }
  }
  return <section className="diagnostics-section">
    <h3>{t("diagnostics.geo.title")}</h3>
    <p className="muted small">{t("diagnostics.geo.hint")}</p>
    <form onSubmit={event => { event.preventDefault(); void run(); }}>
      <Field id="geo-origin" label={t("diagnostics.geo.origin")} required>
        <Input id="geo-origin" type="url" required value={url} placeholder="https://example.com"
          autoComplete="off" spellCheck={false} maxLength={2048} disabled={loading}
          onChange={event => { setUrl(event.target.value); setResult(null); }} />
      </Field>
      <Button type="submit" loading={loading} disabled={!ready || !url.trim()}>{t("diagnostics.geo.run")}</Button>
    </form>
    {result && !result.ok && <Notice variant="error"><strong>{result.error.code}</strong><span>{result.error.message}</span></Notice>}
    {result?.ok && !evidence && <Notice variant="error">{t("diagnostics.aeo.invalid")}</Notice>}
    {result?.ok && evidence && <>
      <p><code>{evidence.origin}</code></p>
      {result.meta.truncated !== false && <Notice variant="info">{t("diagnostics.aeo.partial")}</Notice>}
      <p><code>robots.txt</code>: {t(`diagnostics.geo.${evidence.robots}` as const)} · <code>llms.txt</code>: {t(`diagnostics.geo.${evidence.llms}` as const)}</p>
      <dl><dt>{t("diagnostics.geo.heading")}</dt><dd>{evidence.heading === null ? "—" : t(evidence.heading ? "diagnostics.geo.yes" : "diagnostics.geo.no")}</dd>
      <dt>{t("diagnostics.geo.sections")}</dt><dd>{evidence.sections ?? "—"}</dd>
      <dt>{t("diagnostics.geo.links")}</dt><dd>{evidence.links ?? "—"}</dd></dl>
      <div className="table-wrap"><table className="table"><thead><tr><th>{t("diagnostics.geo.agent")}</th><th>/</th><th>/llms.txt</th><th>/sitemap.xml</th></tr></thead>
      <tbody>{evidence.agents.map(row => <tr key={row.agent}><th scope="row">{row.agent}</th>
      {(["/", "/llms.txt", "/sitemap.xml"] as const).map(path => <td key={path}>{t(`diagnostics.geo.${row.paths[path]}` as const)}</td>)}</tr>)}</tbody></table></div>
      {Array.isArray(result.meta.limitations) && <ul className="report-notes">{result.meta.limitations.filter((item): item is string => typeof item === "string").map((item, index) => <li key={index}>{item}</li>)}</ul>}
      {result.warnings.length > 0 && <ul className="report-notes">{result.warnings.map((item,index) => <li key={index}>{item}</li>)}</ul>}
    </>}
  </section>;
});
