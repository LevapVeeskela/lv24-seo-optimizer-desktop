import { describe, expect, it } from "vitest";
import { parseRobustAnomalies } from "./robustAnomalies";
import normal from "./robust-anomaly-normal.fixture.json";
import partial from "./robust-anomaly-partial.fixture.json";

const parse = (data: unknown = normal.data) => parseRobustAnomalies(
  data, false, normal.data.training.collection_id, normal.data.holdout.collection_id
);

describe("robust anomaly actual backend fixture contract", () => {
  it("renders a complete real CLI result without authorizing alerts", () => {
    const evidence = parse();
    expect(evidence?.scored).toBe(14);
    expect(evidence?.alerts).toBe(1);
    expect(evidence?.weeklyScored).toBe(2);
    expect(evidence?.daily.find(r => r.state === "alert")?.observed).toBe(0);
    expect(normal.meta.truncated).toBe(false);
  });
  it("preserves partial evidence and missing values on strict exit 5", () => {
    const p = parseRobustAnomalies(partial.data, true,
      partial.data.training.collection_id, partial.data.holdout.collection_id);
    expect(p?.scored).toBe(12);
    expect(p?.weeklyScored).toBe(0);
    expect(p?.weekly.every(r => r.state === "unknown" && r.observed === null && r.expected === null)).toBe(true);
    expect(partial.meta.truncated).toBe(true);
  });
  it("rejects mismatched evidence or unsupported profiles", () => {
    expect(parseRobustAnomalies(normal.data, true, normal.data.training.collection_id, normal.data.holdout.collection_id)).toBeNull();
    expect(parseRobustAnomalies(normal.data, false, "0".repeat(64), normal.data.holdout.collection_id)).toBeNull();
    expect(parse({...normal.data, automatic_alerts_authorized: true})).toBeNull();
    expect(parse({...normal.data, alerts: 99})).toBeNull();
    expect(parse({...normal.data, observations: normal.data.observations.slice(1)})).toBeNull();
    expect(parse({...normal.data, observations: [...normal.data.observations.slice(0, 13), normal.data.observations[0]]})).toBeNull();
    expect(parse({...normal.data, observations: normal.data.observations.map((r,i) => i === 0 ? {...r, observed: Infinity} : r)})).toBeNull();
    expect(parse({...normal.data, weekly: {...normal.data.weekly, total_cells: 3}})).toBeNull();
  });
});
