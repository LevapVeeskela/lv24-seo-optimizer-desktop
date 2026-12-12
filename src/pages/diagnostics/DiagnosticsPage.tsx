import { Link } from "react-router-dom";
import { useRootStore } from "@/app/providers/StoreProvider";
import { useI18n } from "@/shared/i18n";
import {
  BingPanel,
  CwvPanel,
  GooglePanel,
  MetrikaPanel,
  YandexPanel,
} from "@/features/diagnostics";
import "@/features/diagnostics/ui/diagnostics.css";
import { GeoPolicyPanel } from "@/features/diagnostics/ui/GeoPolicyPanel";
import { ContentDecayPanel } from "@/features/diagnostics/ui/ContentDecayPanel";
import { TopicPanel } from "@/features/diagnostics/ui/TopicPanel";
import { RegressionPanel } from "@/features/diagnostics/ui/RegressionPanel";
import { AeoPanel } from "@/features/diagnostics/ui/AeoPanel";
import { Badge } from "@/shared/ui/Badge";
import { Button } from "@/shared/ui/Button";
import { Card } from "@/shared/ui/Card";
import { Notice } from "@/shared/ui/Notice";
import { Tabs } from "@/shared/ui/Tabs";
import { RobustAnomalyPanel } from "@/features/diagnostics/ui/RobustAnomalyPanel";
import { EvidenceGraphPanel } from "@/features/diagnostics/ui/EvidenceGraphPanel";
import { ExperimentStatusPanel } from "@/features/diagnostics/ui/ExperimentStatusPanel";
import { KnowledgeSearchPanel } from "@/features/diagnostics/ui/KnowledgeSearchPanel";
import { ManagedJobsPanel } from "@/features/diagnostics/ui/ManagedJobsPanel";
import { EngineCapabilitiesPanel } from "./EngineCapabilitiesPanel";

/**
 * Read-only platform diagnostics: GSC, Yandex Webmaster, Bing, Metrika and
 * Core Web Vitals. Every tab maps to allow-listed engine reads; nothing on
 * this page writes provider or local state.
 */
export function DiagnosticsPage() {
  const { t } = useI18n();
  const { engine } = useRootStore();
  const configPath = engine.status?.configPath ?? null;

  return (
    <div className="page">
      <Card>
        <div className="card-header">
          <div>
            <h2>{t("diagnostics.title")}</h2>
            <p className="muted small">{t("diagnostics.subtitle")}</p>
          </div>
          <Badge tone="neutral">{t("diagnostics.readOnly")}</Badge>
        </div>

        {engine.offline ? (
          <Notice
            variant="info"
            action={
              <Button variant="secondary" onClick={() => void engine.load()}>
                {t("common.retry")}
              </Button>
            }
          >
            <strong>{t("diagnostics.offlineTitle")}</strong>
            <span>{t("diagnostics.offlineHint")}</span>
          </Notice>
        ) : null}

        {!configPath && !engine.loading && !engine.offline ? (
          <Notice
            variant="info"
            action={
              <Link className="btn btn-secondary" to="/settings">
                {t("diagnostics.openSettings")}
              </Link>
            }
          >
            <strong>{t("diagnostics.noWorkspaceTitle")}</strong>
            <span>{t("diagnostics.noWorkspaceHint")}</span>
          </Notice>
        ) : null}

        <p className="muted small">{t("diagnostics.readOnlyHint")}</p>

        <Tabs
          label={t("diagnostics.tabsLabel")}
          items={[
            {
              id: "google",
              label: t("diagnostics.tab.google"),
              content: <GooglePanel />,
            },
            {
              id: "yandex",
              label: t("diagnostics.tab.yandex"),
              content: <YandexPanel />,
            },
            {
              id: "bing",
              label: t("diagnostics.tab.bing"),
              content: <BingPanel />,
            },
            {
              id: "metrika",
              label: t("diagnostics.tab.metrika"),
              content: <MetrikaPanel />,
            },
            {
              id: "cwv",
              label: t("diagnostics.tab.cwv"),
              content: <CwvPanel />,
            },
            { id: "geo", label: "GEO", content: <GeoPolicyPanel /> },
            { id: "decay", label: t("diagnostics.decay.tab"), content: <ContentDecayPanel /> },
            { id: "topics", label: t("diagnostics.topics.tab"), content: <TopicPanel /> },
            { id: "regression", label: t("diagnostics.regression.tab"), content: <RegressionPanel /> },
            { id: "aeo", label: t("diagnostics.tab.aeo"), content: <AeoPanel /> },
            { id: "anomalies", label: t("diagnostics.anomaly.tab"), content: <RobustAnomalyPanel /> },
            { id: "evidence-graph", label: t("diagnostics.graph.tab"), content: <EvidenceGraphPanel /> },
            { id: "experiments", label: t("diagnostics.experiment.tab"), content: <ExperimentStatusPanel /> },
            { id: "knowledge", label: t("diagnostics.knowledge.tab"), content: <KnowledgeSearchPanel /> },
            { id: "jobs", label: t("jobs.title"), content: <ManagedJobsPanel /> },
            { id: "capabilities", label: t("diagnostics.capabilities.tab"), content: <EngineCapabilitiesPanel /> },
          ]}
        />
      </Card>
    </div>
  );
}
