export const NODE_TYPES = ["page", "crawl_run", "finding", "issue", "task", "resolution_receipt"] as const;
type NodeType = typeof NODE_TYPES[number];

const RELATIONS = {
  observed_page_snapshot: ["crawl_run", "page", "stored_crawl_observation"],
  rule_observation: ["page", "finding", "stored_crawl_observation"],
  canonical_declared: ["page", "page", "stored_crawl_observation"],
  shares_local_issue_identity: ["finding", "issue", "current_local_state"],
  shares_local_task_identity: ["finding", "task", "current_local_state"],
  recorded_issue_resolution: ["resolution_receipt", "issue", "historical_local_receipt"],
  recorded_task_verification: ["resolution_receipt", "task", "historical_local_receipt"],
  receipt_uses_run: ["resolution_receipt", "crawl_run", "historical_local_receipt"],
} as const;

export interface GraphNode {
  id: string;
  type: NodeType;
  label: string;
  details: Record<string, string | number | boolean | null>;
}
export interface GraphEdge {
  id: string;
  source: string;
  target: string;
  type: keyof typeof RELATIONS;
  provenance: string;
  details: Record<string, string | number | boolean | null>;
}
export interface GraphRequest { previousRun: number; currentRun: number; url: string; graphDepth: number; limit?: number; }
const record = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);
const sha = (v: unknown): v is string => typeof v === "string" && /^[a-f0-9]{64}$/.test(v);
const integer = (v: unknown): v is number => typeof v === "number" && Number.isSafeInteger(v) && v >= 0;
const detail = (v: unknown): v is string | number | boolean | null =>
  v === null || typeof v === "boolean" || (typeof v === "number" && Number.isFinite(v)) ||
  (typeof v === "string" && v.length <= 4096);
function details(row: Record<string, unknown>, fields: string[]) {
  const out: GraphNode["details"] = {};
  for (const field of fields) {
    if (row[field] !== undefined && detail(row[field])) out[field] = row[field];
  }
  return out;
}
/** Browser URL parsing is deliberately conservative; no outbound navigation. */
export function graphUrl(raw: string): string | null {
  if (raw.length > 2048 || !/^https?:\/\//.test(raw) || /[\s\\#]/.test(raw)) return null;
  try {
    const url = new URL(raw);
    if (!url.hostname || url.username || url.password) return null;
    // Keep the requested path/query verbatim as the backend does.
    const match = raw.match(/^https?:\/\/[^/?]+(\/[^?]*)?(\?.*)?$/);
    if (!match) return null;
    return url.origin + (match[1] || "/") + (match[2] === "?" ? "" : match[2] || "");
  } catch { return null; }
}
export function parseEvidenceGraph(value: unknown, request: GraphRequest) {
  if (!record(value) || value.profile !== "typed_crawl_evidence_graph_v1" ||
    value.site_wide_complete !== false || value.depth !== request.graphDepth ||
    value.page_limit !== (request.limit ?? 30) || !record(value.previous_run) ||
    !record(value.current_run) || value.previous_run.id !== request.previousRun ||
    value.current_run.id !== request.currentRun || !sha(value.previous_run.sha256) ||
    !sha(value.current_run.sha256) || !record(value.counts) || !record(value.counts.node_types) ||
    !Array.isArray(value.nodes) || !Array.isArray(value.edges) ||
    value.nodes.length < 1 || value.nodes.length > 1024 || value.edges.length > 4096 ||
    value.counts.nodes !== value.nodes.length || value.counts.edges !== value.edges.length) return null;
  const nodes = new Map<string, GraphNode>();
  const typeCounts: Record<string, number> = Object.create(null);
  for (const node of value.nodes) {
    if (!record(node) || typeof node.type !== "string" || !NODE_TYPES.includes(node.type as NodeType) ||
      typeof node.id !== "string" || !node.id.startsWith(node.type + ":") ||
      !sha(node.id.slice(node.type.length+1)) || nodes.has(node.id)) return null;
    const type = node.type as NodeType;
    if ((type === "crawl_run" && (!integer(node.run_id) || node.run_id < 1 || !sha(node.evidence_sha256))) ||
      (type === "issue" && (!integer(node.issue_id) || node.issue_id < 1)) ||
      (type === "task" && (!integer(node.task_id) || node.task_id < 1)) ||
      (type === "page" && (!integer(node.distance) || node.distance > request.graphDepth)) ||
      (type === "finding" && (typeof node.rule_id !== "string" || node.rule_id.length > 128))) return null;
    if (["page", "finding"].includes(type) && (typeof node.url !== "string" || !graphUrl(node.url))) return null;
    const label = typeof node.url === "string" ? node.url :
      type === "crawl_run" ? "Run #" + node.run_id :
      type === "issue" ? "Issue #" + node.issue_id :
      type === "task" ? "Task #" + node.task_id : node.id.slice(0, 27);
    if (label.length > 4096) return null;
    nodes.set(node.id, {id:node.id,type,label,details:details(node, [
      "url","rule_id","pairwise_state","current_state","distance","run_id","scope_complete",
      "issue_id","task_id","started_at","finished_at","applied_at","evidence_sha256","plan_sha256"
    ])});
    typeCounts[type] = (typeCounts[type] || 0) + 1;
  }
  const declared = value.counts.node_types;
  if (Object.keys(declared).length !== Object.keys(typeCounts).length ||
      Object.entries(typeCounts).some(([k,v]) => declared[k] !== v) ||
      typeof value.root !== "string" || nodes.get(value.root)?.type !== "page" ||
      nodes.get(value.root)?.label !== graphUrl(request.url)) return null;
  const root = nodes.get(value.root)!;
  const runs = [...nodes.values()].filter(n => n.type === "crawl_run");
  if (runs.length !== 2 || !runs.some(n => n.details.run_id === request.previousRun &&
      n.details.evidence_sha256 === (value.previous_run as Record<string, unknown>).sha256) ||
      !runs.some(n => n.details.run_id === request.currentRun &&
      n.details.evidence_sha256 === (value.current_run as Record<string, unknown>).sha256)) return null;
  const edges: GraphEdge[] = [], seen = new Set<string>();
  for (const edge of value.edges) {
    if (!record(edge) || !sha(edge.id) || seen.has(edge.id) ||
      typeof edge.source !== "string" || typeof edge.target !== "string" ||
      typeof edge.type !== "string" || !Object.hasOwn(RELATIONS,edge.type)) return null;
    const type = edge.type as keyof typeof RELATIONS, rule = RELATIONS[type];
    if (nodes.get(edge.source)?.type !== rule[0] || nodes.get(edge.target)?.type !== rule[1] ||
      edge.source_kind !== rule[2]) return null;
    seen.add(edge.id);
    edges.push({id:edge.id,source:edge.source,target:edge.target,type,provenance:rule[2],
      details:details(edge,["run_id","observation","canonical_state","declaration_state","snapshot_sha256","noindex","role","from_state","to_state"])});
  }
  const counts: Record<string, number | boolean> = {};
  for (const k of ["unobserved_page_run_pairs","outside_origin_declarations","boundary_declarations",
    "omitted_tasks","omitted_canonical_edges"]) {
    if (!integer(value.counts[k])) return null;
    counts[k] = value.counts[k];
  }
  if (typeof value.counts.page_limit_reached !== "boolean") return null;
  counts.page_limit_reached = value.counts.page_limit_reached;
  return {root:root.id,nodes:[...nodes.values()],edges,typeCounts,counts};
}
