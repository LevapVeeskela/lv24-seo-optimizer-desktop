import { useEffect, useState } from "react";
import { cliRun } from "@/shared/cli";
import { useI18n } from "@/shared/i18n";
import { Button } from "@/shared/ui/Button";
import { Card } from "@/shared/ui/Card";
import { Notice } from "@/shared/ui/Notice";
import { Table } from "@/shared/ui/Table";
import { cell, parseLedgerPage, record, type LedgerMode, type LedgerPage } from "../model/recovery";

const PAGE = 50;
type View = {mode: LedgerMode; attemptId?: string; offset: number};
type State = {status: "loading"} | {status: "error"; message: string} | {status: "ready"; page: LedgerPage};

export function RecoveryLedgerCard({configPath, blocked}: {configPath: string | null; blocked: boolean}) {
  const {t} = useI18n();
  if (!configPath || blocked) return <Card><h2>{t("recovery.title")}</h2><p className="muted">{t("recovery.unavailable")}</p></Card>;
  return <Ledger key={configPath} configPath={configPath}/>;
}
function Ledger({configPath}: {configPath: string}) {
  const {t} = useI18n();
  const [view, setView] = useState<View>({mode: "indexing", offset: 0});
  const [revision, setRevision] = useState(0);
  const [state, setState] = useState<State>({status: "loading"});
  function navigate(next: View) {
    setState({status: "loading"});
    setView(next);
  }
  function refresh() {
    setState({status: "loading"});
    setRevision(n => n + 1);
  }
  useEffect(() => {
    let active = true;
    const args = {limit: PAGE, offset: view.offset, ...(view.attemptId ? {id: view.attemptId} : {})};
    void cliRun<unknown>(view.mode === "indexing" ? "indexing_write_attempts" : "report_delivery_attempts", {configPath, args})
      .then(envelope => {
        if (!active) return;
        try {
          const page = parseLedgerPage(envelope, view.mode, view.attemptId);
          if (page.offset !== view.offset || page.limit !== PAGE) throw new Error("INVALID_ENVELOPE");
          setState({status: "ready", page});
        } catch (error) {
          setState({status: "error", message: error instanceof Error ? error.message : "INVALID_ENVELOPE"});
        }
      });
    return () => { active = false; };
  }, [configPath, view, revision]);
  const detail = Boolean(view.attemptId);
  const columns = detail
    ? ["ordinal", "url", "status", "task_id", "error_code", "started_at", "finished_at", "operator_resolution", "operator_evidence_ref"]
    : view.mode === "indexing"
      ? ["id", "kind", "property_id", "period", "claimed_at"]
      : ["id", "kind", "property_id", "channel", "period", "status", "claimed_at", "evidence_ref"];
  return <Card>
    <div className="card-header"><div><h2>{t("recovery.title")}</h2><p className="muted small">{t("recovery.hint")}</p></div>
      <Button onClick={refresh} loading={state.status === "loading"}>{t("recovery.refresh")}</Button>
    </div>
    <div className="page-actions">
      <Button variant={view.mode === "indexing" ? "primary" : "secondary"} onClick={() => navigate({mode:"indexing", offset:0})}>{t("recovery.indexing")}</Button>
      <Button variant={view.mode === "delivery" ? "primary" : "secondary"} onClick={() => navigate({mode:"delivery", offset:0})}>{t("recovery.delivery")}</Button>
      {detail && <Button onClick={() => navigate({mode:"indexing", offset:0})}>{t("recovery.back")}</Button>}
    </div>
    {detail && <h3>{t("recovery.attempt", {id: view.attemptId ?? ""})}</h3>}
    {state.status === "loading" && <p role="status">{t("recovery.loading")}</p>}
    {state.status === "error" && <Notice variant="error">{t("recovery.error")} <code>{state.message}</code></Notice>}
    {state.status === "ready" && <>
      {state.page.warnings.map((warning, i) => <Notice key={i} variant="info">{warning}</Notice>)}
      {state.page.recovery && <div>
        <h4>{t("recovery.categories")}</h4>
        <ul className="service-list">{Object.entries(record(state.page.recovery.counts) ?? {}).map(([key, value]) => <li key={key}><code>{key}</code>: {cell(value)}</li>)}</ul>
        <p className="muted small">{t("recovery.noDispatch")}</p>
      </div>}
      {(["attempt","settlement","handoff","predecessor"] as const).map(key => state.page[key] && <details key={key}><summary><code>{key}</code></summary><pre style={{whiteSpace:"pre-wrap", overflowWrap:"anywhere"}}>{JSON.stringify(state.page[key], null, 2)}</pre></details>)}
      {state.page.rows.length === 0 ? <p>{t("recovery.empty")}</p> :
        <Table caption={t("recovery.title")}>
          <thead><tr>{columns.map(key => <th key={key} scope="col"><code>{key}</code></th>)}{view.mode === "indexing" && !detail && <th scope="col">{t("recovery.open")}</th>}</tr></thead>
          <tbody>{state.page.rows.map((row) => <tr key={cell(detail ? row.ordinal : row.id)}>
            {columns.map(key => <td key={key} style={{overflowWrap:"anywhere", maxWidth:320}}>{cell(row[key])}</td>)}
            {view.mode === "indexing" && !detail && <td><Button onClick={() => navigate({mode:"indexing", attemptId:cell(row.id), offset:0})}>{t("recovery.open")}</Button></td>}
          </tr>)}</tbody>
        </Table>}
      <div className="page-actions">
        <Button disabled={view.offset === 0} onClick={() => navigate({...view, offset:Math.max(0,view.offset-PAGE)})}>{t("recovery.previous")}</Button>
        <span>{t("recovery.range",{start:state.page.rows.length ? view.offset+1 : 0, end:state.page.rows.length ? view.offset+state.page.rows.length : 0, total:state.page.total})}</span>
        <Button disabled={view.offset+PAGE >= state.page.total || view.offset+PAGE > 1_000_000} onClick={() => navigate({...view,offset:view.offset+PAGE})}>{t("recovery.next")}</Button>
      </div>
    </>}
  </Card>;
}
