import { observer } from "mobx-react-lite";
import { useRootStore } from "@/app/providers/StoreProvider";
import { engineFeatureState } from "@/entities/engine/model/types";
import { useI18n } from "@/shared/i18n";
import { Badge } from "@/shared/ui/Badge";

const FEATURES = [
  "job.foreground_crawl.v1",
  "job.durable_run_link.v1",
  "job.progress.v1",
  "job.recovery_inspection.v1",
  "job.recovery_guard.v1",
  "crawl.parallel_batches.v1",
  "crawl.adaptive_batches.v1",
  "report.weekly_anomaly.v1",
  "report.adaptive_anomaly.v1",
  "report.ctr_pooled_history.v1",
  "report.evidence_graph.v1",
  "report.action_plan.v1",
  "report.experiment_status.v1",
  "report.experiment_decision.v1",
  "report.experiment_archive.v1",
  "report.experiment_power.v1",
  "report.experiment_result_binding.v1",
  "report.render_parity.v1",
  "report.knowledge_index.v1",
  "report.knowledge_search.v1",
  "report.knowledge_vectors.v1",
  "report.knowledge_vector_scale.v1",
  "report.multi_graph_lexical.v1",
  "report.multi_graph_semantic.v1",
  "report.multi_graph_cache.v1",
  "report.multi_graph_ann.v1",
  "report.multi_graph_ann_artifact.v1",
  "report.agent_consensus.v1",
  "report.agent_snapshot_bound.v1",
  "report.agent_mistral.v1",
  "report.agent_cloud_adapters.v1",
  "report.agent_top_tier.v1",
  "report.agent_typed_context.v1",
] as const;

/** A feature declaration is not a GUI implementation or runtime readiness check. */
export const EngineCapabilitiesPanel = observer(function EngineCapabilitiesPanel() {
  const { engine } = useRootStore();
  const { t } = useI18n();
  const status = engine.loading || engine.offline ? null : engine.status;
  return (
    <section>
      <h3>{t("diagnostics.capabilities.title")}</h3>
      <p className="muted small">{t("diagnostics.capabilities.hint")}</p>
      <table>
        <thead><tr><th scope="col">{t("diagnostics.capabilities.feature")}</th>
          <th scope="col">{t("diagnostics.capabilities.state")}</th></tr></thead>
        <tbody>
          {FEATURES.map((feature) => {
            const state = engineFeatureState(status, feature);
            const label = state === "supported" ? t("diagnostics.capabilities.supported")
              : state === "unsupported" ? t("diagnostics.capabilities.unsupported")
              : t("diagnostics.capabilities.unknown");
            return <tr key={feature}><td><code>{feature}</code></td>
              <td><Badge tone="neutral">{label}</Badge></td></tr>;
          })}
        </tbody>
      </table>
    </section>
  );
});
