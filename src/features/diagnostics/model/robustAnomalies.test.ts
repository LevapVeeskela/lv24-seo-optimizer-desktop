import { describe, expect, it } from "vitest";
import { parseRobustAnomalies } from "./robustAnomalies";
import adaptive from "./adaptive-anomaly-normal.fixture.json";
import adaptivePartial from "./adaptive-anomaly-partial.fixture.json";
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

describe("adaptive anomaly CLI contract", () => {
  const parseAdaptive = (data:unknown=adaptive.data) => parseRobustAnomalies(data,false,
    adaptive.data.training.collection_id,adaptive.data.holdout.collection_id,true);
  it("preserves training choices and MAE from real CLI", () => {
    const r = parseAdaptive();
    expect(r?.scored).toBe(14);
    expect(r?.weeklyScored).toBe(2);
    expect(r?.alerts).toBe(0);
    expect(r?.daily.every(row=>row.selection?.selected === (row.metric==="clicks"?"theil_sen":"median"))).toBe(true);
    expect(r?.daily.find(row=>row.metric==="clicks")?.expected).toBe(180);
  });
  it("preserves missing evidence and refuses altered selection metadata", () => {
    const r = parseRobustAnomalies(adaptivePartial.data,false,adaptivePartial.data.training.collection_id,
      adaptivePartial.data.holdout.collection_id,true);
    expect(r?.scored).toBe(12);
    expect(r?.weeklyScored).toBe(0);
    expect(r?.weekly.every(row=>row.selection===undefined)).toBe(true);
    expect(parseAdaptive({...adaptive.data,selection_policy:{...adaptive.data.selection_policy,model_promotion_authorized:true}})).toBeNull();
    expect(parseAdaptive({...adaptive.data,observations:adaptive.data.observations.map(row=>({...row,profile_selection:{...row.profile_selection,validation_folds:4}}))})).toBeNull();
    expect(parseAdaptive({...adaptive.data,observations:adaptive.data.observations.map(row=>({...row,profile_selection:{...row.profile_selection,selected:row.metric==="clicks"?"median":"theil_sen"}}))})).toBeNull();
    expect(parseRobustAnomalies(adaptive.data,false,adaptive.data.training.collection_id,adaptive.data.holdout.collection_id)).toBeNull();
  });
});
