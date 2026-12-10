export interface AnomalyRow {
  period: string;
  metric: string;
  state: string;
  observed: number | null;
  expected: number | null;
}
const record = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);
const finite = (v: unknown): v is number => typeof v === "number" && Number.isFinite(v);
const states = ["alert", "within_threshold", "unknown", "abstained", "low_volume"];
function rows(value: unknown, weekly: boolean, trend: boolean): AnomalyRow[] | null {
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
    const expected = weekly || trend ? r.expected : r.weekday_median;
    if (r.state !== "unknown" && (!finite(r.observed) || r.observed < 0 || !finite(expected))) return null;
    out.push({ period, metric: r.metric, state: r.state,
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
export function parseRobustAnomalies(value: unknown, trend: boolean, previous: string, current: string) {
  if (!record(value) || value.automatic_alerts_authorized !== false ||
    !record(value.training) || value.training.collection_id !== previous ||
    !record(value.holdout) || value.holdout.collection_id !== current ||
    value.profile !== (trend ? "weekday_theil_sen_mad_experimental_v3" : "weekday_mad_abstention_experimental_v2") ||
    !record(value.weekly) || value.weekly.profile !== (trend ? "weekly_theil_sen_mad_v1" : "weekly_mad_v1")) return null;
  const daily = rows(value.observations, false, trend);
  const weekly = rows(value.weekly.observations, true, trend);
  if (!daily || !weekly) return null;
  const a = summary(value, daily), b = summary(value.weekly, weekly);
  if (!a || !b) return null;
  return { daily, weekly, ...a, weeklyScored: b.scored, weeklyAlerts: b.alerts };
}
