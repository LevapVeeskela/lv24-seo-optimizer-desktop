import { useState } from "react";
import { observer } from "mobx-react-lite";
import { useRootStore } from "@/app/providers/StoreProvider";
import { engineFeatureState } from "@/entities/engine/model/types";
import { cliRun, type Envelope } from "@/shared/cli";
import { useI18n } from "@/shared/i18n";
import { Button } from "@/shared/ui/Button";
import { Field } from "@/shared/ui/Field";
import { Input } from "@/shared/ui/Input";
import { Notice } from "@/shared/ui/Notice";
import { parseRegistration, parsePowerPlan, validPower } from "../model/experimentPreparation";

interface Props { archive:string; protocol:string; initialName?:string; busy:boolean; setBusy:(v:boolean)=>void; onRegistered:()=>void }
export const ExperimentPreparationPanel=observer(function ExperimentPreparationPanel({archive,protocol,initialName="protocol.json",busy,setBusy,onRegistered}:Props){
  const {t}=useI18n();
  const {engine}=useRootStore();
  const [name,setName]=useState(initialName);
  const [effect,setEffect]=useState("");
  const [sd,setSd]=useState("");
  const [target,setTarget]=useState("0.8");
  const [design,setDesign]=useState("1");
  const [registration,setRegistration]=useState<{key:string;value:Envelope<unknown>;write:boolean}|null>(null);
  const [plan,setPlan]=useState<{key:string;value:Envelope<unknown>}|null>(null);
  const supports=(feature:string)=>!engine.loading&&!engine.offline&&engineFeatureState(engine.status,feature)==="supported";
  const canRegister=supports("report.experiment_archive.v1"),canPower=supports("report.experiment_power.v1");
  const valid=!!archive&&/^[a-f0-9]{64}$/.test(protocol)&&/^[a-zA-Z0-9][a-zA-Z0-9_-]{0,99}\.json$/.test(name);
  const args={experimentArchive:archive,protocolSha256:protocol,protocolName:name};
  const key=JSON.stringify(args);
  const assumptions={assumedEffect:Number(effect),pairSd:Number(sd),targetPower:Number(target),designEffect:Number(design)};
  const powerValid=[effect,sd,target,design].every(v=>v.trim().length>0)&&validPower(assumptions);
  const powerKey=JSON.stringify({...args,...assumptions});
  const envelope=canRegister&&registration?.key===key?registration.value:null;
  const receipt=envelope?.ok&&registration?parseRegistration(envelope.data,envelope.meta,protocol,registration.write):null;
  const powerEnvelope=canPower&&plan?.key===powerKey?plan.value:null;
  const power=powerEnvelope?.ok?parsePowerPlan(powerEnvelope.data,powerEnvelope.meta,protocol,assumptions):null;
  async function register(write:boolean){
    if(!canRegister||!valid||busy||(write&&(!receipt||receipt.registered)))return;
    setBusy(true);setRegistration(null);
    try{
      const value=await cliRun(write?"experiment_register_record":"experiment_register_preview",{args});
      setRegistration({key,value,write});
      if(value.ok&&parseRegistration(value.data,value.meta,protocol,write)?.registered)onRegistered();
    }finally{setBusy(false);}
  }
  async function calculate(){
    if(!canPower||!valid||!powerValid||busy)return;
    setBusy(true);setPlan(null);
    try{const value=await cliRun("experiment_power",{args:{...args,...assumptions}});setPlan({key:powerKey,value});}
    finally{setBusy(false);}
  }
  if(!canRegister&&!canPower)return null;
  return <section className="diagnostics-section">
    <h4>{t("diagnostics.experiment.prepareTitle")}</h4>
    <Notice variant="info">{t("diagnostics.experiment.prepareHint")}</Notice>
    <Field id="experiment-protocol-name" label={t("diagnostics.experiment.protocolName")}>
      <Input id="experiment-protocol-name" value={name} maxLength={105} disabled={busy} onChange={e=>{setName(e.target.value);setRegistration(null);setPlan(null);}}/>
    </Field>
    {canRegister&&<>
      <Button type="button" variant="secondary" disabled={!valid||busy} onClick={()=>void register(false)}>{t("diagnostics.experiment.registerPreview")}</Button>
      {envelope&&!envelope.ok&&<Notice variant="error">{envelope.error.code}: {envelope.error.message}</Notice>}
      {envelope?.ok&&!receipt&&<Notice variant="error">{t("diagnostics.aeo.invalid")}</Notice>}
      {receipt&&<>
        <p>{receipt.registered?t("diagnostics.experiment.registered"):t("diagnostics.experiment.registerPreview")} · {receipt.pairs} {t("diagnostics.experiment.pairs")}</p>
        <p><code>{receipt.dataset}</code></p>
        {!receipt.registered&&<Button type="button" disabled={busy||!valid} onClick={()=>void register(true)}>{t("diagnostics.experiment.registerRecord")}</Button>}
      </>}
    </>}
    {canPower&&<>
      <h4>{t("diagnostics.experiment.powerTitle")}</h4>
      <Notice variant="info">{t("diagnostics.experiment.powerHint")}</Notice>
      <Field id="experiment-effect" label={t("diagnostics.experiment.effect")}>
        <Input id="experiment-effect" inputMode="decimal" value={effect} disabled={busy} onChange={e=>{setEffect(e.target.value);setPlan(null);}}/>
      </Field>
      <Field id="experiment-sd" label={t("diagnostics.experiment.sd")}>
        <Input id="experiment-sd" inputMode="decimal" value={sd} disabled={busy} onChange={e=>{setSd(e.target.value);setPlan(null);}}/>
      </Field>
      <Field id="experiment-target" label={t("diagnostics.experiment.target")}>
        <Input id="experiment-target" inputMode="decimal" value={target} disabled={busy} onChange={e=>{setTarget(e.target.value);setPlan(null);}}/>
      </Field>
      <Field id="experiment-design" label={t("diagnostics.experiment.design")}>
        <Input id="experiment-design" inputMode="decimal" value={design} disabled={busy} onChange={e=>{setDesign(e.target.value);setPlan(null);}}/>
      </Field>
      <Button type="button" variant="secondary" disabled={busy||!valid||!powerValid} onClick={()=>void calculate()}>{t("diagnostics.experiment.powerRun")}</Button>
      {powerEnvelope&&!powerEnvelope.ok&&<Notice variant="error">{powerEnvelope.error.code}: {powerEnvelope.error.message}</Notice>}
      {powerEnvelope?.ok&&!power&&<Notice variant="error">{t("diagnostics.aeo.invalid")}</Notice>}
      {power&&<>
        <dl>
          <dt>{t("diagnostics.experiment.pairs")}</dt><dd>{power.declared}</dd>
          <dt>MDE</dt><dd>{power.mde}</dd>
          <dt>{t("diagnostics.experiment.nominalPower")}</dt><dd>{(power.power*100).toFixed(2)}%</dd>
          <dt>{t("diagnostics.experiment.halfWidth")}</dt><dd>{power.halfWidth.toPrecision(4)}</dd>
          <dt>{t("diagnostics.experiment.requiredPairs")}</dt><dd>{power.required??"—"}</dd>
          <dt>{t("diagnostics.experiment.screen")}</dt><dd>{power.pass?"PASS":"INCOMPLETE"}</dd>
        </dl>
        <ul>{power.reasons.map(v=><li key={v}>{v}</li>)}</ul>
        {Array.isArray(powerEnvelope?.meta.limitations)&&<ul className="report-notes">{powerEnvelope.meta.limitations.filter((v):v is string=>typeof v==="string").map((v,i)=><li key={i}>{v}</li>)}</ul>}
      </>}
    </>}
  </section>;
});
