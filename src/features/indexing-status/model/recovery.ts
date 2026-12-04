import type { Envelope } from "@/shared/cli";

type Row = Record<string, unknown>;
export type LedgerMode = "indexing" | "delivery";
export type LedgerPage = {
  rows: Row[];
  total: number;
  offset: number;
  limit: number;
  attempt: Row | null;
  recovery: Row | null;
  settlement: Row | null;
  handoff: Row | null;
  predecessor: Row | null;
  warnings: string[];
};
export function record(value: unknown): Row | null {
  return typeof value === "object" && value !== null && !Array.isArray(value)
    ? value as Row : null;
}
export function count(value: unknown): number | null {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0 ? value : null;
}
export function cell(value: unknown): string {
  return typeof value === "string" || typeof value === "number" ? String(value) : "—";
}
export function parseLedgerPage(envelope: Envelope<unknown>, mode: LedgerMode, attemptId?: string): LedgerPage {
  if (!envelope.ok) throw new Error(envelope.error.code + ": " + envelope.error.message);
  const data = record(envelope.data);
  const total = count(envelope.meta.total);
  const offset = count(envelope.meta.offset);
  const limit = count(envelope.meta.limit);
  const raw = data?.[attemptId ? "items" : "attempts"];
  if (!data || !Array.isArray(raw) || total === null || offset === null || limit === null ||
      limit < 1 || limit > 500 || raw.length > limit || raw.length > total ||
      (raw.length > 0 && offset + raw.length > total)) {
    throw new Error("INVALID_ENVELOPE");
  }
  const rows = raw.map(record);
  if (rows.some(row => !row)) throw new Error("INVALID_ENVELOPE");
  const checked = rows as Row[];
  for (const row of checked) {
    if (attemptId) {
      if (String(row.attempt_id) !== attemptId || count(row.ordinal) === null ||
          typeof row.url !== "string" || typeof row.status !== "string") throw new Error("INVALID_ENVELOPE");
    } else if (count(row.id) === null || row.id === 0 ||
               typeof row.kind !== "string" || typeof row.property_id !== "string" ||
               typeof row.claimed_at !== "string" ||
               (mode === "delivery" && (typeof row.channel !== "string" || typeof row.status !== "string"))) {
      throw new Error("INVALID_ENVELOPE");
    }
  }
  if (attemptId && String(record(data.attempt)?.id) !== attemptId) throw new Error("INVALID_ENVELOPE");
  return {
    rows: checked, total, offset, limit,
    attempt: record(data.attempt),
    recovery: record(data.recovery), settlement: record(data.settlement),
    handoff: record(data.handoff), predecessor: record(data.predecessor),
    warnings: envelope.warnings,
  };
}
