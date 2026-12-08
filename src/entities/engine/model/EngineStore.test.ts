import { autorun, configure } from "mobx";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@/shared/cli", () => ({ shellStatus: vi.fn() }));

import { shellStatus } from "@/shared/cli";
import { EngineStore } from "./EngineStore";
import type { ShellStatus } from "./types";

describe("EngineStore async actions", () => {
  beforeEach(() => {
    configure({ enforceActions: "always" });
    vi.resetAllMocks();
  });
  afterEach(() => {
    configure({ enforceActions: "observed" });
    vi.restoreAllMocks();
  });

  it("publishes coherent success and failure states without strict-mode warnings", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    const store = new EngineStore();
    const seen: string[] = [];
    const dispose = autorun(() => seen.push(`${store.state}:${store.version}:${store.error?.code ?? ""}`));
    try {
      vi.mocked(shellStatus).mockResolvedValueOnce({ engine: { found: true, version: "0.18.0" } });
      await store.load();
      vi.mocked(shellStatus).mockRejectedValueOnce(new Error("offline"));
      await store.load();
      expect(seen).toEqual(["idle:null:", "loading:null:", "ready:0.18.0:", "loading:0.18.0:", "offline:null:SHELL_UNAVAILABLE"]);
      expect(warn).not.toHaveBeenCalled();
    } finally {
      dispose();
    }
  });

  it("discards a superseded response", async () => {
    const store = new EngineStore();
    let resolve!: (value: ShellStatus) => void;
    vi.mocked(shellStatus).mockImplementationOnce(() => new Promise< ShellStatus>((r) => { resolve = r; }));
    const first = store.load();
    vi.mocked(shellStatus).mockResolvedValueOnce({ engine: { version: "0.18.0" } });
    await store.load();
    resolve({ engine: { version: "0.17.0" } });
    await first;
    expect(store.version).toBe("0.18.0");
  });
});
