import {renderToStaticMarkup} from "react-dom/server";
import {describe,expect,it} from "vitest";
import {I18nProvider,LOCALES} from "@/shared/i18n";
import {ExperimentDraftPanel} from "./ExperimentDraftPanel";

describe("accessible experiment draft start",()=>{
  it("exposes a locale-independent editable ISO date with an accessible format hint",()=>{
    for(const locale of LOCALES){
      const html=renderToStaticMarkup(<I18nProvider locale={locale} onLocaleChange={()=>{}}>
        <ExperimentDraftPanel archive="C:\\synthetic" busy={false} setBusy={()=>{}} onSaved={()=>{}}/>
      </I18nProvider>);
      const input=html.match(/<input[^>]*id="draft-start"[^>]*>/)?.[0];
      expect(input).toBeDefined();
      expect(input).toContain('type="text"');
      expect(input).toContain('placeholder="YYYY-MM-DD"');
      expect(input).toContain('maxLength="10"');
      expect(input).toContain('aria-describedby="draft-start-hint"');
      expect(html).toContain('id="draft-start-hint">YYYY-MM-DD');
      expect(html).toContain('for="draft-start"');
    }
  });
});
