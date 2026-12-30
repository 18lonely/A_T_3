import { useState } from "react";
import type { Contact } from "../shared/bindings/Contact";
import type { LabelledValue } from "../shared/bindings/LabelledValue";
import type { Plan } from "../shared/bindings/Plan";
import type { ShowInfo } from "../shared/bindings/ShowInfo";

import { dayClock, parseClock, parseViDate, viDate } from "../shared/format";
import { t } from "../shared/i18n";
import { AddIcon } from "../shared/icons";
import { PlayFields } from "./PlayFields";
import { Field, Modal, ParsedInput, RemoveButton } from "../shared/ui";

const replaceAt = <T,>(list: T[], index: number, value: T) => list.map((old, i) => (i === index ? value : old));
const removeAt = <T,>(list: T[], index: number) => list.filter((_, i) => i !== index);

const NO_TIME = -1;

export function InfoDialog(props: {
  plan: Plan;
  onSave: (name: string, info: ShowInfo) => Promise<boolean>;
  onClose: () => void;
}) {
  const [name, setName] = useState(props.plan.name);
  const [info, setInfo] = useState(props.plan.info);
  const [badLogo, setBadLogo] = useState(false);
  const [asking, setAsking] = useState(false);
  const set = (change: Partial<ShowInfo>) => setInfo((current) => ({ ...current, ...change }));
  const dirty = name !== props.plan.name || JSON.stringify(info) !== JSON.stringify(props.plan.info);

  const save = async () => {
    // Dòng để trống là dòng người dùng thêm rồi bỏ dở.
    const cleaned = {
      ...info,
      schedule: info.schedule.map((line) => line.trim()).filter(Boolean),
      customFields: info.customFields.filter((f) => f.label.trim() || f.value.trim()),
      contacts: info.contacts.filter((c) => c.name.trim() || c.fields.some((f) => f.value.trim())),
    };
    if (await props.onSave(name, cleaned)) props.onClose();
  };
  const close = () => (dirty ? setAsking(true) : props.onClose());
  const pickLogo = async (file: File | undefined) => {
    if (!file) return;
    const text = file.size <= 500_000 ? await file.text() : "";
    const valid = new DOMParser().parseFromString(text, "image/svg+xml").documentElement.nodeName === "svg";
    setBadLogo(!valid);
    if (valid) set({ logoSvg: text });
  };

  return (
    <Modal
      wide
      title={t("info-title")}
      onClose={close}
      footer={
        <>
          {dirty && <span className="warn">{t("editor-unsaved")}</span>}
          <button type="button" onClick={close}>
            {t("action-cancel")}
          </button>
          <button type="button" className="primary" disabled={!dirty || !name.trim()} onClick={() => void save()}>
            {t("action-save")}
          </button>
        </>
      }
    >
      <form
        className="info"
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        <section>
          <h3>{t("info-basic")}</h3>
          <Field label={t("info-name")} className="span-2">
            <input data-focus maxLength={200} value={name} onChange={(e) => setName(e.target.value)} />
          </Field>
          <Field label={t("info-show")} className="span-2">
            <input maxLength={500} value={info.show} onChange={(e) => set({ show: e.target.value })} />
          </Field>
          <Field label={t("info-productionNo")}>
            <input maxLength={100} value={info.productionNo} onChange={(e) => set({ productionNo: e.target.value })} />
          </Field>
          <Field label={t("info-version")}>
            <input maxLength={100} value={info.version} onChange={(e) => set({ version: e.target.value })} />
          </Field>
          <Field label={t("info-date")}>
            <ParsedInput
              value={info.date}
              format={viDate}
              parse={(text) => (text.trim() ? parseViDate(text) : "")}
              placeholder={t("info-date-example")}
              onChange={(date) => set({ date })}
            />
          </Field>
          <span />
          <Field label={t("info-start")}>
            <ParsedInput
              value={info.start}
              format={dayClock}
              parse={parseClock}
              placeholder={t("info-time-example")}
              onChange={(start) => set({ start })}
            />
          </Field>
          <Field label={t("info-end")}>
            <ParsedInput
              value={info.end ?? NO_TIME}
              format={(end) => (end === NO_TIME ? "" : dayClock(end))}
              parse={(text) => (text.trim() ? parseClock(text) : NO_TIME)}
              placeholder={t("info-time-example")}
              onChange={(end) => set({ end: end === NO_TIME ? null : end })}
            />
          </Field>
          <Field label={t("info-nameColumn")} help={t("info-nameColumn-help")} className="span-2">
            <input
              maxLength={50}
              placeholder={t("plan-col-name")}
              value={info.nameColumn}
              onChange={(e) => set({ nameColumn: e.target.value })}
            />
          </Field>
          <PlayFields value={info} onChange={set} />
          <div className="field span-2">
            <span>{t("info-logo")}</span>
            <div className="logo-pick">
              {info.logoSvg && (
                <img alt="" src={`data:image/svg+xml;charset=utf-8,${encodeURIComponent(info.logoSvg)}`} />
              )}
              <label className="file-button">
                {t("info-logo-pick")}
                <input type="file" accept=".svg" onChange={(e) => void pickLogo(e.target.files?.[0])} />
              </label>
              {info.logoSvg && (
                <button type="button" onClick={() => set({ logoSvg: null })}>
                  {t("info-logo-remove")}
                </button>
              )}
            </div>
            {badLogo && <small className="warn">{t("info-logo-bad")}</small>}
          </div>
        </section>

        <section>
          <h3>{t("info-schedule")}</h3>
          {info.schedule.map((line, index) => (
            <div className="line span-2" key={index}>
              <input
                aria-label={t("info-schedule")}
                maxLength={500}
                placeholder={t("info-schedule-example")}
                value={line}
                onChange={(e) => set({ schedule: replaceAt(info.schedule, index, e.target.value) })}
              />
              <RemoveButton
                label={t("action-remove")}
                onRemove={() => set({ schedule: removeAt(info.schedule, index) })}
              />
            </div>
          ))}
          <button type="button" onClick={() => set({ schedule: [...info.schedule, ""] })}>
            <AddIcon aria-hidden />
            {t("info-schedule-add")}
          </button>

          <h3>{t("info-custom")}</h3>
          <Pairs list={info.customFields} onChange={(customFields) => set({ customFields })} />
          <button type="button" onClick={() => set({ customFields: [...info.customFields, { label: "", value: "" }] })}>
            <AddIcon aria-hidden />
            {t("info-custom-add")}
          </button>

          <h3>{t("info-contacts")}</h3>
          {info.contacts.map((contact, index) => {
            const update = (change: Partial<Contact>) =>
              set({ contacts: replaceAt(info.contacts, index, { ...contact, ...change }) });
            return (
              <div className="contact span-2" key={index}>
                <div className="line">
                  <input
                    aria-label={t("info-contact-name")}
                    placeholder={t("info-contact-name")}
                    maxLength={200}
                    value={contact.name}
                    onChange={(e) => update({ name: e.target.value })}
                  />
                  <RemoveButton
                    label={t("action-remove")}
                    onRemove={() => set({ contacts: removeAt(info.contacts, index) })}
                  />
                </div>
                <Pairs list={contact.fields} onChange={(fields) => update({ fields })} />
                <button type="button" onClick={() => update({ fields: [...contact.fields, { label: "", value: "" }] })}>
                  <AddIcon aria-hidden />
                  {t("info-contact-field-add")}
                </button>
              </div>
            );
          })}
          <button
            type="button"
            onClick={() =>
              set({
                contacts: [
                  ...info.contacts,
                  {
                    name: "",
                    fields: [
                      { label: t("contact-phone"), value: "" },
                      { label: t("contact-email"), value: "" },
                    ],
                  },
                ],
              })
            }
          >
            <AddIcon aria-hidden />
            {t("info-contacts-add")}
          </button>
        </section>
        <button hidden />
      </form>
      {asking && (
        <Modal title={t("editor-discard-title")} onClose={() => setAsking(false)}>
          <div className="dialog-actions">
            <button type="button" onClick={props.onClose}>
              {t("editor-discard")}
            </button>
            <button type="button" className="primary" data-focus onClick={() => setAsking(false)}>
              {t("editor-keep")}
            </button>
          </div>
        </Modal>
      )}
    </Modal>
  );
}

function Pairs({ list, onChange }: { list: LabelledValue[]; onChange: (list: LabelledValue[]) => void }) {
  return list.map((pair, index) => (
    <div className="line pair span-2" key={index}>
      <input
        aria-label={t("info-custom-label")}
        placeholder={t("info-custom-label")}
        maxLength={100}
        value={pair.label}
        onChange={(e) => onChange(replaceAt(list, index, { ...pair, label: e.target.value }))}
      />
      <input
        aria-label={pair.label || t("info-custom-value")}
        placeholder={t("info-custom-value")}
        maxLength={500}
        value={pair.value}
        onChange={(e) => onChange(replaceAt(list, index, { ...pair, value: e.target.value }))}
      />
      <RemoveButton label={t("action-remove")} onRemove={() => onChange(removeAt(list, index))} />
    </div>
  ));
}
