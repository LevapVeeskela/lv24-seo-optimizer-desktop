import {describe, expect, it} from "vitest";
import lexical from "../../../../contracts/cli-v1/geo-topics-lexical.json";
import embedding from "../../../../contracts/cli-v1/geo-topics-embedding.json";
import {parseTopics} from "./topicEvidence";

describe("topic evidence", () => {
  it("keeps lexical clusters and unknown own evidence", () => {
    const r = parseTopics(lexical.data);
    expect(r?.profile).toBe("observed_heading_topics_v1");
    expect(r?.cluster_candidates).toEqual(lexical.data.cluster_candidates);
    expect(r?.gap_candidates[0].own_state).toBe("unknown");
    expect(r?.unknown_own_sources).toEqual(["https://example.com/c"]);
  });
  it("keeps embedding provenance separate from lexical gaps", () => {
    const r = parseTopics(embedding.data);
    expect(r?.profile).toBe("supplied_embedding_topics_v2");
    expect(r?.embedding_model).toBe("fixture-model");
    expect(r?.embedding_dimensions).toBe(2);
    expect(r?.unknown_embedding_sources).toEqual(r?.unassigned);
    expect(r?.gap_candidates[0].own_state).toBe("not_observed_in_supplied_pages");
    expect(r?.cluster_candidates).toEqual(embedding.data.cluster_candidates);
  });
  it("rejects malformed similarities, duplicate group membership and false gap certainty", () => {
    const e = embedding.data;
    const c = e.cluster_candidates[0];
    for (const min_pair_cosine of [NaN,0.79,1.01]) {
      expect(parseTopics({...e,cluster_candidates:[{...c,min_pair_cosine}]})).toBeNull();
    }
    expect(parseTopics({...e,unassigned:[c.pages[0]]})).toBeNull();
    expect(parseTopics({...e,embedding_dimensions:1})).toBeNull();
    expect(parseTopics({...e,unknown_embedding_sources:[c.pages[0]]})).toBeNull();
    expect(parseTopics({...lexical.data,gap_candidates:[{...lexical.data.gap_candidates[0],own_state:"not_observed_in_supplied_pages"}]})).toBeNull();
    expect(parseTopics({...e,counts:{...e.counts,cluster_candidates:2}})).toBeNull();
  });
});
