import { describe, expect, it } from "vitest";
import { configMissing, engineFeatureState, type ShellStatus } from "./types";

function status(overrides: Partial<ShellStatus>): ShellStatus {
  return { desktop: { version: "0.2.2" }, engine: { found: true }, ...overrides };
}

describe("configMissing", () => {
  it("is true only when the shell reported a path and configExists=false", () => {
    expect(configMissing(status({ configPath: "C:\\w\\seo.toml", configExists: false }))).toBe(true);
  });

  it("is false for an existing workspace", () => {
    expect(configMissing(status({ configPath: "C:\\w\\seo.toml", configExists: true }))).toBe(false);
  });

  it("treats an absent flag as unknown, not missing", () => {
    expect(configMissing(status({ configPath: "C:\\w\\seo.toml" }))).toBe(false);
    expect(configMissing(status({}))).toBe(false);
    expect(configMissing(null)).toBe(false);
  });

  it("does not report a moved workspace when no path is configured", () => {
    expect(configMissing(status({ configPath: null, configExists: false }))).toBe(false);
  });
});

describe("engineFeatureState", () => {
  const feature = "report.knowledge_index.v1";
  it("requires a compatible discovered engine and exact explicit declaration", () => {
    const ready = { found: true, compatible: true, version: "0.18.0" };
    expect(engineFeatureState({ engine: ready }, feature)).toBe("unknown");
    expect(engineFeatureState({ engine: { ...ready, features: [feature] } }, feature)).toBe("supported");
    expect(engineFeatureState({ engine: { ...ready, features: [] } }, feature)).toBe("unsupported");
    expect(engineFeatureState({ engine: { ...ready, features: ["report.knowledge_index.v2"] } }, feature)).toBe("unsupported");
    expect(engineFeatureState({ engine: { ...ready, compatible: false, features: [feature] } }, feature)).toBe("unknown");
    expect(engineFeatureState({ engine: { ...ready, found: false, features: [feature] } }, feature)).toBe("unknown");
    expect(engineFeatureState(null, feature)).toBe("unknown");
  });
  it("rejects malformed or oversized declarations as a whole", () => {
    for (const features of [[feature, feature], [feature, "bad. --flag"], [feature, 1],
      Array.from({ length: 129 }, (_, i) => "x." + i), [feature, "x." + "a".repeat(96)]]) {
      const engine = { found: true, compatible: true, features } as ShellStatus["engine"];
      expect(engineFeatureState({ engine }, feature)).toBe("unknown");
    }
  });
});
