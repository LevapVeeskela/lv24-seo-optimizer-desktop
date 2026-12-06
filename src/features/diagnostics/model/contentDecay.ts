export interface DecayRow {
  page: string;
  previous_clicks: number;
  current_clicks: number;
  lost_clicks: number;
  click_drop_pct: number;
  previous_impressions: number;
  current_impressions: number;
}
export interface ContentDecay {
  counts: { matched: number; previous_only: number; current_only: number };
  declining_pages: DecayRow[];
}
function record(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}
function count(v: unknown): v is number {
  return typeof v === "number" && Number.isSafeInteger(v) && v >= 0;
}
export function parseContentDecay(v: unknown): ContentDecay | null {
  if (!record(v) || !record(v.counts) || !Array.isArray(v.declining_pages) || v.declining_pages.length > 100) return null;
  const { matched, previous_only, current_only } = v.counts;
  if (!count(matched) || !count(previous_only) || !count(current_only) || v.declining_pages.length > matched) return null;
  const rows: DecayRow[] = [];
  const pages = new Set<string>();
  for (const r of v.declining_pages) {
    if (!record(r)) return null;
    const {page, previous_clicks, current_clicks, lost_clicks, click_drop_pct, previous_impressions, current_impressions} = r;
    if (typeof page !== "string" || !/^https?:\/\//.test(page) || pages.has(page)
      || !count(previous_clicks) || !count(current_clicks) || !count(lost_clicks) || lost_clicks === 0
      || previous_clicks - current_clicks !== lost_clicks || !count(previous_impressions) || !count(current_impressions)
      || previous_clicks > previous_impressions || current_clicks > current_impressions
      || typeof click_drop_pct !== "number" || !Number.isFinite(click_drop_pct) || click_drop_pct <= 0 || click_drop_pct > 100
      || Math.abs(click_drop_pct - lost_clicks * 100 / previous_clicks) > 0.000051) return null;
    pages.add(page);
    rows.push({page, previous_clicks, current_clicks, lost_clicks, click_drop_pct, previous_impressions, current_impressions});
  }
  return { counts: {matched, previous_only, current_only}, declining_pages: rows };
}
