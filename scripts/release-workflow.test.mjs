import { describe, expect, it } from "vitest";
import { readFileSync } from "node:fs";

const read = (path) => readFileSync(new URL(path, import.meta.url), "utf8");
const workflow = read("../.github/workflows/desktop.yml");
const pin = JSON.parse(read("./cli-checksums.json"));
const runbook = read("../docs/release.md");

describe("desktop release workflow invariants", () => {
  it("pins the Linux Tauri CI image without silently raising the release ABI", () => {
    const ci = read("../.github/workflows/ci.yml");
    expect(ci).toMatch(/- name: linux-x64\s+(?:#[^\n]*\n\s+)*os: ubuntu-24\.04\s+target: x86_64-unknown-linux-gnu/);
    expect(workflow).toMatch(/- name: linux-x64\s+artifact: linux-x64\s+os: ubuntu-22\.04\s+target: x86_64-unknown-linux-gnu/);
  });
  it("checksums the macOS sidecar after ad-hoc signing and before packaging", () => {
    const sign = workflow.indexOf("- name: Ad-hoc sign bundled macOS sidecar");
    const verify = workflow.indexOf("- name: Verify sidecar and record the built checksum");
    const bundle = workflow.indexOf("- name: Build Tauri installers");
    expect(sign).toBeGreaterThan(-1);
    expect(verify).toBeGreaterThan(sign);
    expect(bundle).toBeGreaterThan(verify);
    expect(workflow.slice(verify, bundle)).toContain("--no-hash");
  });
  it("keeps the owner runbook and workflow input on the engine pin", () => {
    expect(workflow).toContain('default: "' + pin.version + '"');
    const procedure = runbook.split("### Build-only run")[1].split("### Post-release")[0];
    const versions = [...procedure.matchAll(/engine_version=(\d+\.\d+\.\d+)/g)].map((m) => m[1]);
    expect(versions).toEqual([pin.version, pin.version]);
    expect(runbook).toContain('MIN_ENGINE_VERSION` is `' + pin.version + '`');
  });
});
