import { useState } from "react";
import { observer } from "mobx-react-lite";
import { useRootStore } from "@/app/providers/StoreProvider";
import { cliRun, type Envelope } from "@/shared/cli";
import { useI18n } from "@/shared/i18n";
import { Badge } from "@/shared/ui/Badge";
import { Button } from "@/shared/ui/Button";
import { Field } from "@/shared/ui/Field";
import { Input } from "@/shared/ui/Input";
import { Notice } from "@/shared/ui/Notice";
import { parseAeoEvidence } from "../model/aeoEvidence";

export const AeoPanel = observer(function AeoPanel() {
  const { t } = useI18n();
  const { engine } = useRootStore();
  const [url, setUrl] = useState("");
  const [loading, setLoading] = useState(false);
  const [result, setResult] = useState<Envelope<unknown> | null>(null);
  const [checkedUrl, setCheckedUrl] = useState("");
  const evidence = result?.ok ? parseAeoEvidence(result.data) : null;
  const ready = !engine.offline && !engine.loading && engine.status?.engine?.compatible === true;

  async function run() {
    if (!ready || loading || !url.trim()) return;
    const submittedUrl = url.trim();
    setLoading(true);
    setResult(null);
    setCheckedUrl(submittedUrl);
    try {
      setResult(await cliRun("geo_content", { args: { url: submittedUrl } }));
    } finally {
      setLoading(false);
    }
  }

  return (
    <section className="diagnostics-section">
      <h3>{t("diagnostics.aeo.title")}</h3>
      <p className="muted small">{t("diagnostics.aeo.hint")}</p>
      <form onSubmit={(event) => { event.preventDefault(); void run(); }}>
        <Field id="diagnostics-aeo-url" label={t("diagnostics.aeo.url")} required>
          <Input id="diagnostics-aeo-url" type="url" required value={url}
            placeholder="https://example.com/article" autoComplete="off"
            spellCheck={false} maxLength={2048} disabled={loading}
            onChange={(event) => setUrl(event.target.value)} />
        </Field>
        <Button type="submit" loading={loading} disabled={!ready || !url.trim()}>
          {t("diagnostics.aeo.run")}
        </Button>
      </form>
      {result && <p className="muted small"><code>{checkedUrl}</code></p>}
      {result && !result.ok && <Notice variant="error">
        <strong>{result.error.code}</strong><span>{result.error.message}</span>
        {result.error.next_action && <span>{result.error.next_action}</span>}
      </Notice>}
      {result?.ok && !evidence && <Notice variant="error">{t("diagnostics.aeo.invalid")}</Notice>}
      {result?.ok && evidence && <>
        <Badge tone={evidence.state === "observed" ? "neutral" : "warning"}>
          {t(evidence.state === "observed" ? "diagnostics.aeo.observed" : "diagnostics.aeo.unknown")}
        </Badge>
        {result.meta.truncated !== false && <Notice variant="info">{t("diagnostics.aeo.partial")}</Notice>}
        {evidence.signals && <dl>
          {Object.entries(evidence.signals).map(([key, count]) => <div key={key}>
            <dt><code>{key}</code></dt><dd>{count}</dd>
          </div>)}
        </dl>}
        {Array.isArray(result.meta.limitations) && <ul className="report-notes">
          {result.meta.limitations.filter((item): item is string => typeof item === "string").map((item, index) => <li key={index}>{item}</li>)}
        </ul>}
        {result.warnings.length > 0 && <ul className="report-notes">
          {result.warnings.map((item, index) => <li key={index}>{item}</li>)}
        </ul>}
      </>}
    </section>
  );
});
