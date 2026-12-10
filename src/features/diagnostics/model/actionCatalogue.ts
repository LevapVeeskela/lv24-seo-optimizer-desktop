import { parseEvidenceGraph, type GraphRequest } from "./evidenceGraph";

const kinds = ["review_observed_failure", "collect_missing_evidence",
  "review_resolution_candidate", "review_historical_receipt"] as const;
type Kind = typeof kinds[number];
const record = (v: unknown): v is Record<string, unknown> =>
  typeof v === "object" && v !== null && !Array.isArray(v);
const sha = (v: unknown): v is string => typeof v === "string" && /^[a-f0-9]{64}$/.test(v);
const count = (v: unknown): v is number => typeof v === "number" && Number.isSafeInteger(v) && v >= 0;

/** Matches Python's canonical JSON on the graph's integer/string/bool schema.
 * Reject unsupported values instead of approximating their representation. */
function canonical(value: unknown): string {
  if (value === null || typeof value === "boolean") return JSON.stringify(value);
  if (typeof value === "number" && Number.isSafeInteger(value)) return JSON.stringify(value);
  if (typeof value === "string") {
    return JSON.stringify(value).replace(/[\u007f-\uffff]/g, c =>
      "\\u" + c.charCodeAt(0).toString(16).padStart(4, "0"));
  }
  if (Array.isArray(value)) return "[" + value.map(canonical).join(",") + "]";
  if (record(value)) {
    const keys = Object.keys(value).sort();
    if (keys.some(k => /[^\x20-\x7e]/.test(k))) throw new Error("non-ASCII graph key");
    return "{" + keys.map(k => canonical(k) + ":" + canonical(value[k])).join(",") + "}";
  }
  throw new Error("unsupported graph value");
}

export async function digest(value: unknown) {
  const bytes = new TextEncoder().encode(canonical(value));
  const result = await globalThis.crypto.subtle.digest("SHA-256", bytes);
  return Array.from(new Uint8Array(result), b => b.toString(16).padStart(2, "0")).join("");
}

export interface ReviewCandidate {
  id: string;
  kind: Kind;
  target: string;
  label: string;
  evidence: string[];
}

export async function parseActionCatalogue(
  data: unknown, graphData: unknown, truncated: unknown, request: GraphRequest
) {
  try {
    const graph = parseEvidenceGraph(graphData, request);
    if (!graph || typeof truncated !== "boolean" || !record(data) ||
        data.profile !== "bounded_review_action_plan_v1" ||
        data.root !== graph.root || data.execution_authorized !== false ||
        data.site_wide_complete !== false || data.proposal_validated !== false ||
        data.selected_actions !== null || !record(data.budget) ||
        data.budget.max_actions !== 10 || data.budget.writes !== 0 ||
        data.budget.model_calls !== 0 || data.budget.external_tool_calls !== 0 ||
        !record(data.previous_run) || data.previous_run.id !== request.previousRun ||
        !record(data.current_run) || data.current_run.id !== request.currentRun ||
        !sha(data.graph_sha256) || !sha(data.catalogue_sha256) ||
        !count(data.candidate_count) || !count(data.omitted_actions) ||
        !Array.isArray(data.candidates) || data.candidates.length > 10 ||
        data.candidate_count !== data.candidates.length + data.omitted_actions ||
        data.candidates.length !== Math.min(10,data.candidate_count)) return null;
    if (await digest({data:graphData,truncated}) !== data.graph_sha256) return null;
    if (await digest({graph_sha256:data.graph_sha256,budget:10,actions:data.candidates}) !== data.catalogue_sha256) return null;
    const nodes = new Map(graph.nodes.map(n => [n.id,n]));
    const edges = new Map(graph.edges.map(e => [e.id,e]));
    const candidates: ReviewCandidate[] = [];
    const seen = new Set<string>();
    let lastPriority = -1;
    for (const action of data.candidates) {
      if (!record(action) || !sha(action.id) || seen.has(action.id) ||
        typeof action.kind !== "string" || !kinds.includes(action.kind as Kind) ||
        typeof action.target_node !== "string" ||
        action.human_review_required !== true || action.execution_authorized !== false ||
        !Array.isArray(action.evidence_edge_ids) ||
        new Set(action.evidence_edge_ids).size !== action.evidence_edge_ids.length) return null;
      const target = nodes.get(action.target_node);
      const kind = action.kind as Kind;
      const priority = kinds.indexOf(kind);
      if (!target || priority < lastPriority ||
          !action.evidence_edge_ids.every(e => sha(e) && edges.has(e))) return null;
      lastPriority = priority;
      const {id,...body} = action;
      if (await digest(body) !== id) return null;
      seen.add(id);
      candidates.push({id,kind,target:target.id,label:target.label,evidence:action.evidence_edge_ids});
    }
    return {candidates,omitted:data.omitted_actions,total:data.candidate_count,
      graphSha:data.graph_sha256,catalogueSha:data.catalogue_sha256};
  } catch {
    // Includes unavailable Web Crypto and representations outside the supported schema.
    return null;
  }
}
