export interface AnomalyRow {
  period: string;
  metric: string;
  state: string;
  observed: number | null;
  expected: number | null;
  selection?: ProfileSelection;
}
const record = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);
const finite = (v: unknown): v is number => typeof v === "number" && Number.isFinite(v);
const states = ["alert", "within_threshold", "unknown", "abstained", "low_volume"];
interface ProfileSelection {
  selected: "median" | "theil_sen";
  median_mae: number;
  trend_mae: number;
  trend_wins: number;
}
function selection(value: unknown): ProfileSelection | null {
  if (!record(value) || value.validation_folds !== 3 ||
      !finite(value.median_mae) || value.median_mae < 0 ||
      !finite(value.trend_mae) || value.trend_mae < 0 ||
      !finite(value.trend_wins) || !Number.isInteger(value.trend_wins) ||
      value.trend_wins < 0 || value.trend_wins > 3 ||
      typeof value.positive_validation_forecasts !== "boolean") return null;
  const eligible = value.positive_validation_forecasts && value.median_mae > 0 && value.trend_wins >= 2;
  const delta = value.trend_mae - 0.8 * value.median_mae;
  // Backend chooses on summed errors, then divides by 3. Permit only numerical
  // roundoff at the threshold; the declared profile remains authoritative.
  const tolerance = Number.EPSILON * Math.max(1,value.median_mae) * 4;
  if (value.selected !== "median" && value.selected !== "theil_sen") return null;
  if (value.selected === "theil_sen" && (!eligible || delta > tolerance)) return null;
  if (value.selected === "median" && eligible && delta < -tolerance) return null;
  const chosen = value.selected;
  return {selected: chosen, median_mae:value.median_mae, trend_mae:value.trend_mae,
    trend_wins:value.trend_wins};
}
function rows(value: unknown, weekly: boolean, trend: boolean, adaptive: boolean): AnomalyRow[] | null {
  if (!Array.isArray(value) || value.length !== (weekly ? 2 : 14)) return null;
  const seen = new Set<string>();
  const out: AnomalyRow[] = [];
  for (const r of value) {
    if (!record(r) || (r.metric !== "clicks" && r.metric !== "impressions") ||
      typeof r.state !== "string" || !states.includes(r.state)) return null;
    const iso = (x: unknown): x is string => typeof x === "string" && /^\d{4}-\d{2}-\d{2}$/.test(x);
    let period: string;
    if (weekly) {
      if (!iso(r.start) || !iso(r.end)) return null;
      period = r.start + " – " + r.end;
    } else {
      if (!iso(r.date)) return null;
      period = r.date;
    }
    const key = period + r.metric;
    if (seen.has(key)) return null;
    seen.add(key);
    const expected = weekly || trend || adaptive ? r.expected : r.weekday_median;
    if (r.state !== "unknown" && (!finite(r.observed) || r.observed < 0 || !finite(expected))) return null;
    const chosen = adaptive && r.state !== "unknown" ? selection(r.profile_selection) : null;
    if (adaptive && r.state !== "unknown" && !chosen) return null;
    if (adaptive && r.state === "unknown" && r.profile_selection !== undefined) return null;
    out.push({ period, metric: r.metric, state: r.state,
      ...(chosen ? {selection:chosen} : {}),
      observed: r.state === "unknown" ? null : r.observed as number,
      expected: r.state === "unknown" ? null : expected as number });
  }
  if (new Set(out.map(r => r.period)).size !== (weekly ? 1 : 7)) return null;
  return out;
}
function summary(data: Record<string, unknown>, observations: AnomalyRow[]) {
  const scored = observations.filter(r => r.state === "alert" || r.state === "within_threshold").length;
  const alerts = observations.filter(r => r.state === "alert").length;
  return data.total_cells === observations.length && data.scored_cells === scored && data.alerts === alerts
    ? { scored, alerts } : null;
}
export function parseRobustAnomalies(value: unknown, trend: boolean, previous: string, current: string, adaptive = false) {
  if (!record(value) || value.automatic_alerts_authorized !== false ||
    !record(value.training) || value.training.collection_id !== previous ||
    !record(value.holdout) || value.holdout.collection_id !== current ||
    value.profile !== (adaptive ? "weekday_adaptive_mad_experimental_v4" : trend ? "weekday_theil_sen_mad_experimental_v3" : "weekday_mad_abstention_experimental_v2") ||
    !record(value.weekly) || value.weekly.profile !== (adaptive ? "weekly_adaptive_mad_v1" : trend ? "weekly_theil_sen_mad_v1" : "weekly_mad_v1")) return null;
  if (adaptive && (trend || !record(value.selection_policy) ||
      value.selection_policy.profile !== "training_rolling_origin_v1" ||
      value.selection_policy.folds !== 3 ||
      value.selection_policy.minimum_relative_mae_improvement !== 0.2 ||
      value.selection_policy.minimum_trend_wins !== 2 ||
      value.selection_policy.model_promotion_authorized !== false)) return null;
  const daily = rows(value.observations, false, trend, adaptive);
  const weekly = rows(value.weekly.observations, true, trend, adaptive);
  if (!daily || !weekly) return null;
  const a = summary(value, daily), b = summary(value.weekly, weekly);
  if (!a || !b) return null;
  return { daily, weekly, ...a, weeklyScored: b.scored, weeklyAlerts: b.alerts };
}
