import { describe, expect, it } from "vitest";
import observed from "../../../../contracts/cli-v1/geo-content-observed.json";
import unknown from "../../../../contracts/cli-v1/geo-content-unknown.json";
import { parseAeoEvidence } from "./aeoEvidence";

describe("AEO evidence", () => {
  it("reads the generated engine evidence without inventing counts", () => {
    expect(parseAeoEvidence(observed.data)).toEqual({
      state: "observed",
      signals: observed.data.signals,
    });
  });
  it("keeps unknown distinct from zero", () => {
    expect(parseAeoEvidence(unknown.data)).toEqual({ state: "unknown", signals: null });
    expect(unknown.meta.truncated).toBe(true);
  });
  it.each([
    { state: "unknown", signals: {} },
    { state: "observed", signals: null },
    { state: "observed", signals: { tables: -1 } },
    { state: "observed", signals: { tables: "1" } },
    { state: "observed", signals: { tables: NaN } },
  ])("rejects invalid payload %j", (value) => {
    expect(parseAeoEvidence(value)).toBeNull();
  });
});
