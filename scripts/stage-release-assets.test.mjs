import { existsSync, readFileSync, readdirSync, renameSync } from "node:fs";
import { join } from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import { cleanupTempDirs, fakeSignature, runScript, tempDir, writeText } from "./release-fixtures.mjs";

afterAll(cleanupTempDirs);

const PRODUCT = "LV24 SEO Optimizer";
const VERSION = "0.10.0";
const IMAGE = `${PRODUCT}_${VERSION}_amd64.AppImage`;
const NORMALIZED = IMAGE.replace(/ /g, ".");
const TARGET = "x86_64-unknown-linux-gnu";

function fixture({ product = true, archive = false } = {}) {
  const root = tempDir("stage-linux");
  const bundle = join(root, "bundle");
  const out = join(root, "release");
  const info = writeText(root, "build-info.json", JSON.stringify({ version: "0.18.0" }));
  writeText(bundle, "appimage/linuxdeploy-07333c6-x86_64.AppImage", "build helper");
  writeText(bundle, "appimage/linuxdeploy-plugin-appimage.AppImage", "build helper");
  writeText(bundle, "appimage/linuxdeploy-plugin-appimage.AppImage.tar.gz", "helper archive");
  writeText(bundle, "appimage/linuxdeploy-plugin-appimage.AppImage.tar.gz.sig", fakeSignature("helper"));
  writeText(bundle, `deb/${PRODUCT}_${VERSION}_amd64.deb`, "deb");
  writeText(bundle, `rpm/${PRODUCT}-${VERSION}-1.x86_64.rpm`, "rpm");
  if (product) {
    writeText(bundle, `appimage/${IMAGE}`, "product-image");
    const signed = archive ? `${IMAGE}.tar.gz` : IMAGE;
    if (archive) writeText(bundle, `appimage/${signed}`, "product-archive");
    writeText(bundle, `appimage/${signed}.sig`, fakeSignature(signed));
  }
  return { bundle, out, info };
}

function stage(f) {
  return runScript("stage-release-assets.mjs", [
    "--target", TARGET, "--version", VERSION, "--product-name", PRODUCT,
    "--bundle-root", f.bundle, "--out", f.out, "--build-info", f.info, "--require-updater",
  ]);
}

describe("Linux release staging", () => {
  it.each([false, true])("ignores tool AppImages, binds the product updater (archive=%s)", (archive) => {
    const f = fixture({ archive });
    const result = stage(f);
    expect(result.status, result.stderr).toBe(0);
    expect(readFileSync(join(f.out, NORMALIZED), "utf8")).toBe("product-image");
    const metadata = JSON.parse(readFileSync(join(f.out, "updater-linux-x86_64.json"), "utf8"));
    expect(metadata.asset).toBe(archive ? `${NORMALIZED}.tar.gz` : NORMALIZED);
    expect(metadata.signature).toBe(fakeSignature(archive ? `${IMAGE}.tar.gz` : IMAGE));
    expect(readdirSync(f.out).some((name) => name.includes("linuxdeploy"))).toBe(false);
  });

  it("rejects a helper-only bundle rather than staging a build tool", () => {
    const f = fixture({ product: false });
    const result = stage(f);
    expect(result.status).toBe(1);
    expect(result.stderr).toContain("Linux AppImage");
    expect(existsSync(f.out)).toBe(false);
  });

  it("rejects a product signature from another directory", () => {
    const f = fixture();
    const path = writeText(f.bundle, `foreign/${IMAGE}.sig`, fakeSignature("foreign"));
    renameSync(join(f.bundle, "appimage", `${IMAGE}.sig`), join(f.bundle, "appimage", "removed.sig"));
    expect(existsSync(path)).toBe(true);
    const result = stage(f);
    expect(result.status).toBe(1);
    expect(result.stderr).toContain("must be siblings");
    expect(existsSync(f.out)).toBe(false);
  });

  it("rejects duplicate product AppImages, including normalized names", () => {
    const f = fixture();
    writeText(f.bundle, `another/${NORMALIZED}`, "second product");
    const result = stage(f);
    expect(result.status).toBe(1);
    expect(result.stderr).toContain("Linux AppImage");
    expect(result.stderr).toContain("2");
    expect(existsSync(f.out)).toBe(false);
  });
});
