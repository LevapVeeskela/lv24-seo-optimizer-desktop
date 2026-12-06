type PolicyState = "allowed" | "disallowed" | "unknown";
type SourceState = "observed" | "absent" | "unknown" | "not_attempted";
const PATHS = ["/", "/llms.txt", "/sitemap.xml"] as const;
export interface GeoPolicy {
  origin: string;
  robots: SourceState;
  llms: SourceState;
  heading: boolean | null;
  sections: number | null;
  links: number | null;
  agents: { agent: string; paths: Record<(typeof PATHS)[number], PolicyState> }[];
}

function record(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}
function isSource(value: unknown): value is SourceState {
  return value === "observed" || value === "absent" || value === "unknown" || value === "not_attempted";
}
function isPolicy(value: unknown): value is PolicyState {
  return value === "allowed" || value === "disallowed" || value === "unknown";
}
function isCount(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}
export function parseGeoPolicy(value: unknown): GeoPolicy | null {
  if (!record(value) || typeof value.origin !== "string" || !record(value.robots) || !record(value.llms_txt)) return null;
  const robots = value.robots.state;
  const llms = value.llms_txt.state;
  if (!isSource(robots) || robots === "not_attempted" || !isSource(llms)) return null;
  const { heading_present: heading, section_count: sections, list_link_count: links } = value.llms_txt;
  if (llms === "observed") {
    if (typeof heading !== "boolean" || !isCount(sections) || !isCount(links)) return null;
  } else if (heading !== null || sections !== null || links !== null) return null;
  if (robots === "unknown" && llms !== "not_attempted") return null;
  if (!Array.isArray(value.agents) || value.agents.length < 1 || value.agents.length > 64) return null;
  const agents: GeoPolicy["agents"] = [];
  const seen = new Set<string>();
  for (const item of value.agents) {
    if (!record(item) || typeof item.agent !== "string" || !/^[A-Za-z0-9_-]{1,64}$/.test(item.agent) || seen.has(item.agent) || !record(item.paths)) return null;
    const paths = item.paths;
    const root = paths["/"], file = paths["/llms.txt"], sitemap = paths["/sitemap.xml"];
    if (!isPolicy(root) || !isPolicy(file) || !isPolicy(sitemap)) return null;
    if (robots === "unknown" && [root, file, sitemap].some(v => v !== "unknown")) return null;
    seen.add(item.agent);
    agents.push({ agent: item.agent, paths: { "/": root, "/llms.txt": file, "/sitemap.xml": sitemap } });
  }
  return { origin: value.origin, robots, llms, heading: heading as boolean | null, sections: sections as number | null, links: links as number | null, agents };
}
