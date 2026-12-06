export interface AeoEvidence {
  state: "observed" | "unknown";
  signals: Record<string, number> | null;
}

function record(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export function parseAeoEvidence(value: unknown): AeoEvidence | null {
  if (!record(value)) return null;
  if (value.state === "unknown" && value.signals === null) {
    return { state: "unknown", signals: null };
  }
  if (value.state !== "observed" || !record(value.signals)) return null;
  const entries = Object.entries(value.signals);
  if (entries.length === 0 || entries.length > 64) return null;
  if (!entries.every(([key, count]) => /^[a-z0-9_]{1,64}$/.test(key)
      && typeof count === "number" && Number.isSafeInteger(count) && count >= 0)) return null;
  return { state: "observed", signals: Object.fromEntries(entries) as Record<string, number> };
}
