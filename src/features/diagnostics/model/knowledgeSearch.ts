import { NODE_TYPES, graphUrl } from "./evidenceGraph";
export type KnowledgeMode="lexical"|"cosine"|"hybrid"|"ann";
const record=(v:unknown):v is Record<string,unknown>=>typeof v==="object"&&v!==null&&!Array.isArray(v);
const sha=(v:unknown):v is string=>typeof v==="string"&&/^[a-f0-9]{64}$/.test(v);
const count=(v:unknown):v is number=>typeof v==="number"&&Number.isSafeInteger(v)&&v>=0;
const ident=(v:unknown):v is string=>typeof v==="string"&&NODE_TYPES.some(t=>v.startsWith(t+":")&&sha(v.slice(t.length+1)));
const relations:Record<string,string[]>={observed_page_snapshot:["crawl_run","page","stored_crawl_observation"],rule_observation:["page","finding","stored_crawl_observation"],canonical_declared:["page","page","stored_crawl_observation"],shares_local_issue_identity:["finding","issue","current_local_state"],shares_local_task_identity:["finding","task","current_local_state"],recorded_issue_resolution:["resolution_receipt","issue","historical_local_receipt"],recorded_task_verification:["resolution_receipt","task","historical_local_receipt"],receipt_uses_run:["resolution_receipt","crawl_run","historical_local_receipt"]};
const run=(v:unknown)=>record(v)&&count(v.id)&&v.id>0&&sha(v.sha256)&&typeof v.scope_complete==="boolean";
export function parseKnowledge(data:unknown,meta:unknown,manifest:string,mode:KnowledgeMode,model:string,artifactSha?:string){
  if((artifactSha!==undefined&&mode!=="ann")||!record(data)||!record(meta)||!sha(manifest)||data.manifest_sha256!==manifest||
    data.profile!=="multi_graph_global_bm25_v1"||data.execution_authorized!==false||data.site_wide_complete!==false||
    !Array.isArray(data.graphs)||data.graphs.length<2||data.graphs.length>8||
    !count(data.candidate_nodes)||data.candidate_nodes>4096||!count(meta.total)||meta.total>data.candidate_nodes||
    !count(meta.request_count)||typeof meta.truncated!=="boolean"||
    !Array.isArray(data.hits)||data.hits.length!==Math.min(meta.total,10)||!count(data.omitted_incident_edges))return null;
  const graphs=new Map<string,{nodes:number;partial:boolean}>();
  let nodes=0;
  for(const g of data.graphs){
    if(!record(g)||!sha(g.graph_sha256)||graphs.has(g.graph_sha256)||g.source_state!=="unverified"||
       typeof g.source_truncated!=="boolean"||!count(g.node_count)||g.node_count<1||
       !run(g.previous_run)||!run(g.current_run))return null;
    graphs.set(g.graph_sha256,{nodes:g.node_count,partial:g.source_truncated});nodes+=g.node_count;
  }
  if(nodes!==data.candidate_nodes)return null;
  if(mode==="lexical"){
    if(meta.request_count!==0||data.ranking_profile!==undefined||data.embedding_model!==undefined||data.ann!==undefined)return null;
  }else{
    const profile={cosine:"multi_graph_cosine_v1",hybrid:"multi_graph_rrf_k60_v1",ann:"multi_graph_sign_sketch_ann_v1"}[mode];
    if(data.ranking_profile!==profile||data.embedding_model!==model||data.model_promotion_authorized!==false||
       !count(data.embedding_dimensions)||data.embedding_dimensions<2||data.embedding_dimensions>1024||
       meta.request_count<1||meta.total!==nodes)return null;
    if(data.vector_cache!==undefined&&(data.vector_cache!=="verified"||data.compatibility_probes!==graphs.size||!count(data.vector_bytes)||data.vector_bytes>32000000))return null;
    if(mode==="ann"){
      if(data.vector_cache!=="verified"||!record(data.ann)||data.ann.candidate_budget!==64||
        data.ann.exact_scores!==Math.min(nodes,64)||data.ann.approximate!==(nodes>64)||data.ann.persistent_index!==(artifactSha!==undefined)||
        (artifactSha!==undefined?(!sha(artifactSha)||data.ann.artifact_sha256!==artifactSha):data.ann.artifact_sha256!==undefined))return null;
    }else if(data.ann!==undefined)return null;
  }
  const seen=new Set<string>();
  const hits:{key:string;graph:string;id:string;type:string;label:string;rule:string;incident:number;edges:{id:string;type:string;other:string;provenance:string}[]}[]=[];
  let omitted=0;
  for(const h of data.hits){
    if(!record(h)||!sha(h.graph_sha256)||!graphs.has(h.graph_sha256)||!record(h.node)||
      !ident(h.node.id)||h.node.type!==h.node.id.split(":")[0]||!count(h.incident_edge_count)||
      !Array.isArray(h.edges)||h.edges.length>20||h.edges.length!==Math.min(h.incident_edge_count,20))return null;
    const n=h.node,key=h.graph_sha256+":"+n.id;
    if(seen.has(key))return null;seen.add(key);
    if((n.type==="page"||n.type==="finding")&&(typeof n.url!=="string"||!graphUrl(n.url)))return null;
    const edges:typeof hits[number]["edges"]=[],edgeIds=new Set<string>();
    for(const e of h.edges){
      if(!record(e)||!sha(e.id)||edgeIds.has(e.id)||!ident(e.source)||!ident(e.target)||
        (e.source!==n.id&&e.target!==n.id)||typeof e.type!=="string"||!Object.hasOwn(relations,e.type))return null;
      const r=relations[e.type];
      if(e.source.split(":")[0]!==r[0]||e.target.split(":")[0]!==r[1]||e.source_kind!==r[2])return null;
      edgeIds.add(e.id);edges.push({id:e.id,type:e.type,other:e.source===n.id?e.target:e.source,provenance:r[2]});
    }
    omitted+=h.incident_edge_count-h.edges.length;
    hits.push({key,graph:h.graph_sha256,id:n.id as string,type:n.type as string,label:typeof n.url==="string"?n.url:n.id as string,
      rule:typeof n.rule_id==="string"&&n.rule_id.length<=128?n.rule_id:"",incident:h.incident_edge_count,edges});
  }
  if(omitted!==data.omitted_incident_edges||meta.truncated!==(meta.total>hits.length||omitted>0||[...graphs.values()].some(g=>g.partial)))return null;
  return {hits,nodes,total:meta.total,graphs:[...graphs.entries()],omitted,requests:meta.request_count,
    approximate:mode==="ann"&&nodes>64};
}

export function parseAnnReceipt(data:unknown,meta:unknown,manifest:string,model:string,created:boolean,expected?:string){
  if(!record(data)||!record(meta)||!sha(manifest)||data.profile!=="knowledge_sign_sketch_v1"||
    data.manifest_sha256!==manifest||data.model!==model||data.created!==created||
    data.model_promotion_authorized!==false||!sha(data.artifact_sha256)||
    (expected!==undefined&&data.artifact_sha256!==expected)||
    !count(data.artifact_bytes)||data.artifact_bytes<1||data.artifact_bytes>3000000||
    !count(data.dimensions)||data.dimensions<2||data.dimensions>1024||
    !count(data.node_count)||data.node_count<1||data.node_count>4096||
    meta.request_count!==0||meta.total!==data.node_count||typeof meta.truncated!=="boolean")return null;
  return {sha:data.artifact_sha256,bytes:data.artifact_bytes,nodes:data.node_count,dimensions:data.dimensions,created};
}
