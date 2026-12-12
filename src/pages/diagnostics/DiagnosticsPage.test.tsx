import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it, vi } from "vitest";
import { StoreProvider } from "@/app/providers/StoreProvider";
import type { RootStore } from "@/app/model/RootStore";
import { DiagnosticsStore } from "@/features/diagnostics";
import { I18nProvider, LOCALES, translate } from "@/shared/i18n";
import { DiagnosticsPage } from "./DiagnosticsPage";

function renderPage(offline = false, features?: string[]): string {
  const engine = {
    status: offline
      ? null
      : {
          configPath: "C:\\ws\\seo.toml",
          platform: "windows",
          paths: { exportDir: "C:\\exports" },
          engine: { found: true, compatible: true, version: "0.17.0", features },
        },
    loading: false,
    offline,
    load: vi.fn(),
  };
  return renderToStaticMarkup(
    <I18nProvider locale="en" onLocaleChange={() => {}}>
      <StoreProvider
        store={
          {
            engine,
            diagnostics: new DiagnosticsStore(),
          } as unknown as RootStore
        }
      >
        <MemoryRouter>
          <DiagnosticsPage />
        </MemoryRouter>
      </StoreProvider>
    </I18nProvider>,
  );
}

describe("DiagnosticsPage", () => {
  it("renders the five platform tabs and one section per group", () => {
    const html = renderPage();
    expect(html).toContain("Platform diagnostics");
    expect(html).toContain("Read-only");
    expect(html).toContain("Google");
    expect(html).toContain("Yandex");
    expect(html).toContain("Bing");
    expect(html).toContain("Metrika");
    expect(html).toContain("Core Web Vitals");
    // One control per platform group is rendered even while its tab is hidden.
    expect(html).toContain("URL inspection");
    expect(html).toContain("Indexing history");
    expect(html).toContain("URL info");
    expect(html).toContain("Reporting window");
    expect(html).toContain("Lighthouse audits");
    expect(html).toContain("Inspect URL");
    expect(html).toContain("Recrawl queue");
    expect(html).toContain("Query/page joins");
    expect(html).toContain("Goals");
    expect(html).toContain("Run audits");
  });

  it("shows feature declarations without inferring support from version", () => {
    expect(renderPage()).toContain("Unknown");
    const html = renderPage(false, ["report.knowledge_index.v1"]);
    expect(html).toContain("Declared engine interfaces");
    expect(html).toContain("report.knowledge_index.v1");
    expect(html).toContain("Not declared");
    expect(html).toContain(">Declared<");
    expect(renderPage(true, ["report.knowledge_index.v1"])).not.toContain(">Declared<");
  });

  it("gates managed jobs on the explicit engine capability",()=>{
    expect(renderPage()).toContain("The selected engine does not declare managed crawl jobs.");
    expect(renderPage(false,["job.foreground_crawl.v1"])).toContain("Queue job");
    expect(renderPage(false,["job.foreground_crawl.v1"])).toContain("Request cancellation");
    expect(renderPage(false,["job.foreground_crawl.v1"])).not.toContain("Inspect recovery evidence");
    expect(renderPage(false,["job.foreground_crawl.v1","job.recovery_inspection.v1"])).toContain("Inspect recovery evidence");
    expect(renderPage(true,["job.foreground_crawl.v1"])).not.toContain("Queue job");
  });

  it("gates anomaly controls on the explicit weekly feature", () => {
    const legacy = renderPage();
    expect(legacy).toContain("The selected engine does not declare this interface");
    const enabled = renderPage(false, ["report.weekly_anomaly.v1"]);
    expect(enabled).not.toContain("The selected engine does not declare this interface");
    expect(enabled).toContain("Training collection SHA-256");
    expect(enabled).toContain("Analyze anomalies");
    expect(renderPage(true, ["report.weekly_anomaly.v1"])).toContain("The selected engine does not declare this interface");
  });

  it("disables adaptive mode until both explicit capabilities are present", () => {
    expect(renderPage(false, ["report.weekly_anomaly.v1"])).toContain('<option value="adaptive" disabled="">');
    expect(renderPage(false, ["report.weekly_anomaly.v1","report.adaptive_anomaly.v1"])).toContain('<option value="adaptive">');
  });

  it("gates the evidence graph on the declared interface", () => {
    expect(renderPage()).toContain("The selected engine does not declare the evidence graph interface");
    const enabled = renderPage(false, ["report.evidence_graph.v1"]);
    expect(enabled).not.toContain("The selected engine does not declare the evidence graph interface");
    expect(enabled).toContain("Previous crawl run ID");
    expect(enabled).toContain("Inspect graph");
    expect(renderPage(true, ["report.evidence_graph.v1"])).toContain("The selected engine does not declare the evidence graph interface");
  });

  it("gates knowledge ranking modes by explicit capabilities",()=>{
    expect(renderPage()).toContain("The selected engine does not declare this search mode");
    const lexical=renderPage(false,["report.multi_graph_lexical.v1"]);
    expect(lexical).toContain('<option value="cosine" disabled="">');
    expect(lexical).toContain('<option value="ann" disabled="">');
    const all=renderPage(false,["report.multi_graph_lexical.v1","report.multi_graph_semantic.v1","report.multi_graph_cache.v1","report.multi_graph_ann.v1"]);
    expect(all).toContain('<option value="cosine">');
    expect(all).toContain('<option value="ann">');
  });

  it("gates experiment archive inspection on explicit engine capability",()=>{
    expect(renderPage()).toContain("The selected engine does not declare experiment inspection");
    const enabled=renderPage(false,["report.experiment_status.v1"]);
    expect(enabled).not.toContain("The selected engine does not declare experiment inspection");
    expect(enabled).toContain("Choose archive folder");
    expect(enabled).toContain("Inspect experiment");
  });

  it("has no write action on the diagnostics page", () => {
    const html = renderPage();
    expect(html).not.toContain("allowWrite");
    expect(html).not.toContain("Confirm");
    expect(html).not.toContain("Apply");
  });

  it("explains an offline engine without hiding the tabs", () => {
    const html = renderPage(true);
    expect(html).toContain("Engine offline");
    expect(html).toContain("URL inspection");
  });

  it("keeps the read-only contract in every locale", () => {
    for (const locale of LOCALES) {
      expect(translate(locale, "diagnostics.readOnly").trim()).not.toBe("");
      expect(translate(locale, "diagnostics.title").trim()).not.toBe("");
    }
  });
});
