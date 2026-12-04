import { describe, it, expect } from "vitest";
import { parseEnvelope } from "@/shared/cli";
import { parseLedgerPage } from "./recovery";
import indexing from "../../../../contracts/cli-v1/indexing-write-attempts.json";
import items from "../../../../contracts/cli-v1/indexing-write-items.json";
import delivery from "../../../../contracts/cli-v1/report-delivery-attempts.json";

describe("recovery ledger contract", () => {
  it("reads actual generated indexing and delivery evidence", () => {
    const page = parseLedgerPage(parseEnvelope(indexing), "indexing");
    expect(page.rows[0].kind).toBe("recrawl");
    expect(page.total).toBe(1);
    const detail = parseLedgerPage(parseEnvelope(items), "indexing", "1");
    expect(detail.rows.map(r => r.status)).toEqual(["accepted","dispatching","planned"]);
    expect(detail.recovery?.dispatch_authorized).toBe(false);
    expect(detail.rows[0].task_id).toBe("fixture-receipt");
    expect(detail.total).toBe(3);
    const sent = parseLedgerPage(parseEnvelope(delivery), "delivery");
    expect(sent.rows[0].status).toBe("pending");
  });
  it("rejects mismatched attempt ids and malformed pagination", () => {
    expect(() => parseLedgerPage(parseEnvelope(items), "indexing", "2")).toThrow("INVALID_ENVELOPE");
    expect(() => parseLedgerPage(parseEnvelope({...indexing,meta:{...indexing.meta,total:null}}), "indexing")).toThrow("INVALID_ENVELOPE");
    expect(() => parseLedgerPage(parseEnvelope({...indexing,data:{attempts:[{}]}}), "indexing")).toThrow("INVALID_ENVELOPE");
  });
  it("never treats unavailable evidence as an empty ledger", () => {
    expect(() => parseLedgerPage(parseEnvelope({ok:false,error:{code:"WRITE_DISABLED",message:"ledger unavailable"},meta:{},warnings:[]}), "delivery")).toThrow("WRITE_DISABLED");
  });
});
