/**
 * `shell_status` is owned by the Rust shell and serialized in camelCase.
 * Fields are optional here because the desktop must render an honest
 * "offline/unknown" state when a field is absent instead of assuming a
 * healthy engine.
 */
export interface DesktopInfo {
  name?: string;
  version?: string;
  identifier?: string;
}

export interface EngineInfo {
  found?: boolean;
  version?: string;
  path?: string;
  source?: string;
  minimumVersion?: string;
  compatible?: boolean;
  /** Null/absent means the engine did not provide a valid capability manifest. */
  features?: readonly string[] | null;
  error?: { code?: string; message?: string } | null;
}

export interface ShellPaths {
  appConfigDir?: string;
  appDataDir?: string;
  logDir?: string;
  /** App-owned export directory accepted by `write_text_file`. */
  exportDir?: string;
}

export interface ShellStatus {
  desktop?: DesktopInfo;
  engine?: EngineInfo;
  configPath?: string | null;
  configExists?: boolean;
  dataDir?: string | null;
  platform?: string;
  arch?: string;
  /** Installed bundle type reported by the shell: deb, rpm, appimage, msi, nsis, app or unknown. */
  bundleKind?: string | null;
  paths?: ShellPaths;
}

export type EngineState = "idle" | "loading" | "ready" | "offline";

export function engineVersion(status: ShellStatus | null): string | null {
  if (!status) {
    return null;
  }
  const version = status.engine?.version ?? null;
  return version?.trim() || null;
}

export function desktopVersion(status: ShellStatus | null): string | null {
  if (!status) {
    return null;
  }
  const version = status.desktop?.version ?? null;
  return version?.trim() || null;
}

/** An engine is usable only when it was found and its version is supported. */
export function engineReady(status: ShellStatus | null): boolean {
  if (!status) {
    return false;
  }
  if (!status.engine) {
    return false;
  }
  if (status.engine.found === false) {
    return false;
  }
  return status.engine.compatible !== false;
}

/**
 * The shell reported a workspace path but the file is gone (moved or deleted).
 * An absent `configExists` is "unknown", not "missing": older shells omit it.
 */
export function configMissing(status: ShellStatus | null): boolean {
  return Boolean(status?.configPath) && status?.configExists === false;
}

export type FeatureState = "supported" | "unsupported" | "unknown";

/** Exact declared feature identity, not a version heuristic or execution permission. */
export function engineFeatureState(status: ShellStatus | null, feature: string): FeatureState {
  const engine = status?.engine;
  if (engine?.found !== true || engine.compatible !== true || !Array.isArray(engine.features)) {
    return "unknown";
  }
  const ids = engine.features;
  const valid = ids.length <= 128 && new Set(ids).size === ids.length &&
    ids.every((id) => typeof id === "string" && id.length <= 96 &&
      /^[a-z0-9_]+(?:\.[a-z0-9_]+)+$/.test(id));
  if (!valid) return "unknown";
  return ids.includes(feature) ? "supported" : "unsupported";
}
