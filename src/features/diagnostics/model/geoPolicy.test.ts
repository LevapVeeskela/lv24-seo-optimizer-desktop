import { describe, expect, it } from "vitest";
import observed from "../../../../contracts/cli-v1/geo-policy-observed.json";
import unknown from "../../../../contracts/cli-v1/geo-policy-unknown.json";
import { parseGeoPolicy } from "./geoPolicy";

describe("GEO policy", () => {
  it("preserves the generated policy matrix and counts", () => {
    const result = parseGeoPolicy(observed.data);
    expect(result?.agents).toEqual(observed.data.agents);
    expect(result?.sections).toBe(observed.data.llms_txt.section_count);
    expect(result?.heading).toBe(true);
  });
  it("preserves unknown and not attempted evidence", () => {
    const result = parseGeoPolicy(unknown.data);
    expect(result?.robots).toBe("unknown");
    expect(result?.llms).toBe("not_attempted");
    expect(result?.sections).toBeNull();
    expect(result?.agents.every(row => Object.values(row.paths).every(v => v === "unknown"))).toBe(true);
  });
  it("rejects contradictory or malformed evidence", () => {
    expect(parseGeoPolicy({...unknown.data, agents: observed.data.agents})).toBeNull();
    expect(parseGeoPolicy({...observed.data, llms_txt: {...observed.data.llms_txt, section_count: -1}})).toBeNull();
    expect(parseGeoPolicy({...observed.data, agents: [observed.data.agents[0], observed.data.agents[0]]})).toBeNull();
  });
});
