import {describe, expect, it} from "vitest";
import fixture from "../../../../contracts/cli-v1/content-decay-partial.json";
import {parseContentDecay} from "./contentDecay";

describe("stored GSC content decay", () => {
  it("keeps exact matched declines and unmatched counts", () => {
    const result = parseContentDecay(fixture.data);
    expect(result?.counts).toEqual({current_only: 0, matched: 1, previous_only: 1});
    expect(result?.declining_pages).toEqual(fixture.data.declining_pages);
  });
  it("distinguishes an observed zero from an absent row", () => {
    const row = fixture.data.declining_pages[0];
    const data = {...fixture.data, declining_pages: [{...row, current_clicks: 0, lost_clicks: 100, click_drop_pct: 100}]};
    expect(parseContentDecay(data)?.declining_pages[0].current_clicks).toBe(0);
    expect(parseContentDecay({...fixture.data, declining_pages: []})?.declining_pages).toEqual([]);
  });
  it("rejects malformed counts and inconsistent arithmetic", () => {
    const row = fixture.data.declining_pages[0];
    for (const change of [{lost_clicks: 41}, {click_drop_pct: 99}, {current_clicks: -1}, {page: "file:///tmp/a"}, {previous_impressions: 1}]) {
      expect(parseContentDecay({...fixture.data, declining_pages: [{...row, ...change}]})).toBeNull();
    }
    expect(parseContentDecay({...fixture.data, counts: {...fixture.data.counts, matched: 0}})).toBeNull();
    expect(parseContentDecay({...fixture.data, counts: {...fixture.data.counts, matched: 2}, declining_pages: [row,row]})).toBeNull();
  });
});
