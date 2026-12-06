type CountKey = "pages" | "own_pages" | "unknown_sources" | "cluster_candidates" | "gap_candidates";
export type TopicCluster =
  | { pages: string[]; shared_tokens: string[] }
  | { pages: string[]; min_pair_cosine: number };
export interface TopicGap {
  heading_phrase: string;
  competitor_page_count: number;
  example_pages: string[];
  own_state: "unknown" | "not_observed_in_supplied_pages";
}
export interface TopicEvidence {
  profile: "observed_heading_topics_v1" | "supplied_embedding_topics_v2";
  origin: string;
  counts: Record<CountKey, number>;
  cluster_candidates: TopicCluster[];
  gap_candidates: TopicGap[];
  unassigned: string[];
  unknown_own_sources: string[];
  embedding_model?: string;
  embedding_dimensions?: number;
  unknown_embedding_sources?: string[];
}
function record(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}
function count(v: unknown, max: number): v is number {
  return typeof v === "number" && Number.isSafeInteger(v) && v >= 0 && v <= max;
}
function str(v: unknown, max: number): v is string {
  return typeof v === "string" && v.length > 0 && v.length <= max;
}
function url(v: unknown): v is string {
  if (!str(v, 8192)) return false;
  try {
    const u = new URL(v);
    return ["http:", "https:"].includes(u.protocol) && !u.username && !u.password;
  } catch { return false; }
}
function urls(v: unknown, max: number): v is string[] {
  return Array.isArray(v) && v.length <= max && v.every(url) && new Set(v).size === v.length;
}
export function parseTopics(v: unknown): TopicEvidence | null {
  if (!record(v) || !url(v.origin) || !record(v.counts)) return null;
  const {profile, origin, counts, cluster_candidates: clusters, gap_candidates: gaps, unassigned, unknown_own_sources: unknown} = v;
  if (profile !== "observed_heading_topics_v1" && profile !== "supplied_embedding_topics_v2") return null;
  if (!count(counts.pages,500) || !count(counts.own_pages,counts.pages) || !count(counts.unknown_sources,counts.pages) || !count(counts.cluster_candidates,250) || !count(counts.gap_candidates,15000)) return null;
  if (!urls(unassigned,counts.own_pages) || !urls(unknown,counts.own_pages) || unknown.length > counts.unknown_sources) return null;
  if (!Array.isArray(clusters) || clusters.length !== Math.min(100,counts.cluster_candidates) || !Array.isArray(gaps) || gaps.length !== Math.min(100,counts.gap_candidates)) return null;
  const used = new Set<string>(unassigned);
  const parsedClusters: TopicCluster[] = [];
  for (const row of clusters) {
    if (!record(row) || !urls(row.pages,counts.own_pages) || row.pages.length < 2 || row.pages.some(p => used.has(p))) return null;
    row.pages.forEach(p => used.add(p));
    if (profile === "observed_heading_topics_v1") {
      if (!Array.isArray(row.shared_tokens) || row.shared_tokens.length > 20 || !row.shared_tokens.every(t => str(t,300))) return null;
      parsedClusters.push({pages:row.pages,shared_tokens:row.shared_tokens});
    } else {
      if (typeof row.min_pair_cosine !== "number" || !Number.isFinite(row.min_pair_cosine) || row.min_pair_cosine < 0.8 || row.min_pair_cosine > 1) return null;
      parsedClusters.push({pages:row.pages,min_pair_cosine:row.min_pair_cosine});
    }
  }
  if (used.size > counts.own_pages) return null;
  const parsedGaps: TopicGap[] = [];
  for (const row of gaps) {
    if (!record(row) || !str(row.heading_phrase,1000) || !count(row.competitor_page_count,counts.pages-counts.own_pages) || row.competitor_page_count < 1 || !urls(row.example_pages,5) || row.example_pages.length !== Math.min(5,row.competitor_page_count) || row.own_state !== (unknown.length ? "unknown" : "not_observed_in_supplied_pages")) return null;
    parsedGaps.push({heading_phrase:row.heading_phrase,competitor_page_count:row.competitor_page_count,example_pages:row.example_pages,own_state:row.own_state as TopicGap["own_state"]});
  }
  const result: TopicEvidence = {profile,origin,counts:{pages:counts.pages,own_pages:counts.own_pages,unknown_sources:counts.unknown_sources,cluster_candidates:counts.cluster_candidates,gap_candidates:counts.gap_candidates},cluster_candidates:parsedClusters,gap_candidates:parsedGaps,unassigned,unknown_own_sources:unknown};
  if (profile === "supplied_embedding_topics_v2") {
    if (!str(v.embedding_model,128) || !count(v.embedding_dimensions,1024) || v.embedding_dimensions < 2 || v.min_cosine !== 0.8 || !urls(v.unknown_embedding_sources,counts.own_pages) || v.unknown_embedding_sources.some(p => !unassigned.includes(p))) return null;
    result.embedding_model = v.embedding_model;
    result.embedding_dimensions = v.embedding_dimensions;
    result.unknown_embedding_sources = v.unknown_embedding_sources;
  }
  return result;
}
