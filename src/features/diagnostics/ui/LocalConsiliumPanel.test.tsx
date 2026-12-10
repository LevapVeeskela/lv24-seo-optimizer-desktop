import {renderToStaticMarkup} from "react-dom/server";
import {describe,expect,it} from "vitest";
import {StoreProvider} from "@/app/providers/StoreProvider";
import type {RootStore} from "@/app/model/RootStore";
import {I18nProvider} from "@/shared/i18n";
import {parseActionCatalogue} from "../model/actionCatalogue";
import fixture from "../model/consilium-agree.fixture.json";
import {LocalConsiliumPanel} from "./LocalConsiliumPanel";

const capabilities=["report.agent_consensus.v1","report.agent_typed_context.v1","report.agent_snapshot_bound.v1"];
const request={previousRun:1,currentRun:2,url:"https://example.com/a",graphDepth:1};
async function render(features:string[],offline=false){
  const catalogue=await parseActionCatalogue(fixture.catalogue.data,fixture.graph.data,fixture.graph.meta.truncated,request);
  if(!catalogue)throw Error("actual CLI catalogue refused");
  const workspace="C:\\ws\\seo.toml";
  const engine={status:{configPath:workspace,engine:{found:true,compatible:true,version:"0.18.0",features}},loading:false,offline};
  return renderToStaticMarkup(<I18nProvider locale="en" onLocaleChange={()=>{}}>
    <StoreProvider store={{engine} as unknown as RootStore}>
      <LocalConsiliumPanel catalogue={catalogue} request={request} workspace={workspace} locked={false} onBusy={()=>{}} onSelect={()=>{}}/>
    </StoreProvider></I18nProvider>);
}
describe("local consilium capability gate",()=>{
  it("requires all three capabilities and explicit model aliases",async()=>{
    for(const missing of capabilities){
      expect(await render(capabilities.filter(c=>c!==missing))).toContain("The selected engine does not declare snapshot-bound typed agent review");
    }
    const html=await render(capabilities);
    expect(html).not.toContain("The selected engine does not declare snapshot-bound typed agent review");
    expect(html).toContain("Planner model");
    expect(html).toContain("Reviewer model");
    expect(html).toMatch(/<button[^>]*disabled[^>]*>Run local consilium/);
    expect(await render(capabilities,true)).toContain("The selected engine does not declare snapshot-bound typed agent review");
  });

  it("exposes cloud provider selection only under explicit cloud adapter capability",async()=>{
    const local=await render(capabilities);
    expect(local).not.toContain('id="consilium-planner-provider"');
    const cloud=await render([...capabilities,"report.agent_cloud_adapters.v1"]);
    expect(cloud).toContain('id="consilium-planner-provider"');
    expect(cloud).toContain('id="consilium-reviewer-provider"');
    expect(cloud).toContain('<option value="mistral">mistral</option>');
    expect(cloud).toMatch(/<button[^>]*disabled[^>]*>Run local consilium/);
    expect(await render([...capabilities,"report.agent_cloud_adapters.v1"],true)).not.toContain('id="consilium-planner-provider"');
  });
  it("enables top-tier coverage only when declared",async()=>{
    expect(await render(capabilities)).not.toContain("Strict review requires every highest-priority candidate");
    expect(await render([...capabilities,"report.agent_top_tier.v1"])).toContain("Strict review requires every highest-priority candidate");
    expect(await render([...capabilities,"report.agent_top_tier.v1"],true)).not.toContain("Strict review requires every highest-priority candidate");
  });
});
