import { useEffect, useState } from "react";
import type { PlanBackend } from "../shared/backend";
import type { CameraPreset } from "../shared/bindings/CameraPreset";
import type { Input } from "../shared/bindings/Input";
import type { PtzCamera } from "../shared/bindings/PtzCamera";
import type { PtzView } from "../shared/bindings/PtzView";
import type { ViscaWire } from "../shared/bindings/ViscaWire";
import { t } from "../shared/i18n";
import { AddIcon, EditIcon, WarningIcon } from "../shared/icons";
import { mergeCamera } from "../shared/ptz";
import { TrackChoices } from "../shared/TrackBox";
import { Field, IconButton, RemoveButton, Segmented } from "../shared/ui";
import { InputSelect } from "./InputSelect";

/** Cổng và cách đánh số preset thường gặp của từng kiểu truyền (mục 14.4 của tài liệu BA). */
const WIRES: Record<ViscaWire, { port: number; firstPreset: number }> = {
  sony: { port: 52381, firstPreset: 0 },
  udp: { port: 1259, firstPreset: 1 },
  tcp: { port: 5678, firstPreset: 1 },
};
const NUMBERS = [1, 2, 3, 4, 5, 6, 7, 8];

const newCamera = (number: number): PtzCamera => ({
  id: "",
  name: `Camera ${number}`,
  link: { type: "visca", wire: "sony", host: "", port: WIRES.sony.port, address: 1, firstPreset: 0 },
  speed: 50,
  presets: [],
  light: "follow",
  tallyInput: null,
  green: false,
  track: { picture: "", onAir: "gentle", lost: "home", lostPreset: 1 },
});

/** Khai báo camera, một trong ba thẻ của hộp thoại thiết bị (S14). */
export function CameraSetup({ backend, inputs, view }: { backend: PlanBackend; inputs: Input[] | null; view: PtzView }) {
  const [cameras, setCameras] = useState<PtzCamera[] | null>(null);
  const [draft, setDraft] = useState<PtzCamera | null>(null);
  // Tốc độ, đèn và input ảo của preset đổi ở bảng PTZ, nên đọc lại mỗi khi bên đó đổi.
  const signature = JSON.stringify(
    view.cameras.map(({ id, speed, light, presets, track }) => [id, speed, light, presets, track.onAir, track.lost, track.lostPreset]),
  );
  useEffect(() => void backend.ptzSetup().then((setup) => setCameras(setup.cameras)), [backend, signature]);
  if (!cameras) return null;
  const save = async (next: PtzCamera[]) => {
    await backend.setPtzSetup({ cameras: next });
    setCameras((await backend.ptzSetup()).cameras);
  };
  if (draft) {
    return (
      <CameraForm
        camera={draft}
        inputs={inputs}
        onCancel={() => setDraft(null)}
        onSave={(camera) => {
          setDraft(null);
          void backend.ptzSetup().then(({ cameras }) => {
            const known = cameras.some((old) => old.id === camera.id);
            return save(known ? cameras.map((old) => (old.id === camera.id ? mergeCamera(old, draft, camera) : old)) : [...cameras, camera]);
          });
        }}
      />
    );
  }
  return (
    <>
      <p className="muted">{t("camera-setup-help")}</p>
      {cameras.length === 0 && <p>{t("ptz-none")}</p>}
      <ul className="device-list">
        {cameras.map((camera) => {
          const state = view.cameras.find(({ id }) => id === camera.id)?.state ?? "checking";
          return (
            <li key={camera.id}>
              <div>
                <b>{camera.name}</b>
                <small>{linkText(camera)}</small>
              </div>
              <span className="device-state" data-warn={state !== "ready" && state !== "checking"} title={t(`camera-${state}-help`)}>
                {state !== "ready" && state !== "checking" && <WarningIcon aria-hidden />}
                {t(`camera-${state}`)}
              </span>
              <IconButton label={t("camera-edit", { name: camera.name })} onClick={() => setDraft(camera)}>
                <EditIcon aria-hidden />
              </IconButton>
              <RemoveButton label={t("camera-delete", { name: camera.name })} onRemove={() => void save(cameras.filter((old) => old.id !== camera.id))} />
            </li>
          );
        })}
      </ul>
      <button type="button" onClick={() => setDraft(newCamera(cameras.length + 1))}>
        <AddIcon aria-hidden />
        {t("camera-add")}
      </button>
    </>
  );
}

function linkText({ link }: PtzCamera): string {
  if (link.type === "vmix") return t("camera-via-vmix", { input: link.input?.title || t("input-choose") });
  return `${t(`camera-wire-${link.wire}`)} · ${link.host || t("camera-no-host")}:${link.port}`;
}

function CameraForm(props: { camera: PtzCamera; inputs: Input[] | null; onSave: (camera: PtzCamera) => void; onCancel: () => void }) {
  const { inputs } = props;
  const [camera, setCamera] = useState(props.camera);
  const { link } = camera;
  const [port, setPort] = useState(link.type === "visca" ? String(link.port) : String(WIRES.sony.port));
  const number = /^\d{1,5}$/.test(port.trim()) ? Number(port) : 0;
  const portOk = link.type === "vmix" || (number >= 1 && number <= 65535);
  const change = (part: Partial<PtzCamera>) => setCamera({ ...camera, ...part });
  const preset = (number: number, part: Partial<CameraPreset>) => {
    const old = camera.presets.find((p) => p.number === number) ?? { number, name: "", input: null };
    change({ presets: [...camera.presets.filter((p) => p.number !== number), { ...old, ...part }].sort((a, b) => a.number - b.number) });
  };
  return (
    <form
      className="camera-form"
      noValidate
      onSubmit={(event) => {
        event.preventDefault();
        if (portOk) props.onSave({ ...camera, link: link.type === "visca" ? { ...link, port: number } : link });
      }}
    >
      <Field label={t("camera-name")}>
        <input autoFocus maxLength={50} value={camera.name} onChange={(event) => change({ name: event.target.value })} />
      </Field>
      <div className="field">
        <label>{t("camera-link")}</label>
        <Segmented
          label={t("camera-link")}
          value={link.type}
          options={[
            { value: "visca", label: t("camera-link-visca") },
            { value: "vmix", label: t("camera-link-vmix") },
          ]}
          onChange={(type) => {
            if (type === link.type) return;
            change({ link: type === "vmix" ? { type, input: null } : newCamera(1).link, presets: camera.presets.map((p) => ({ ...p, input: null })) });
          }}
        />
        <small>{t(`camera-link-${link.type}-help`)}</small>
      </div>
      {link.type === "vmix" ? (
        <Field label={t("camera-input")} className="span-2" help={inputs ? undefined : t("camera-input-offline")}>
          <InputSelect value={link.input} inputs={inputs} onChange={(input) => change({ link: { type: "vmix", input } })} />
        </Field>
      ) : (
        <>
          <Field label={t("camera-wire")} className="span-2">
            <select
              value={link.wire}
              onChange={(event) => {
                const wire = event.target.value as ViscaWire;
                setPort(String(WIRES[wire].port));
                change({ link: { ...link, wire, ...WIRES[wire], address: 1 } });
              }}
            >
              {(Object.keys(WIRES) as ViscaWire[]).map((wire) => (
                <option key={wire} value={wire}>
                  {t(`camera-wire-${wire}`)}
                </option>
              ))}
            </select>
          </Field>
          <Field label={t("camera-host")} help={t("camera-host-help")}>
            <input spellCheck={false} autoComplete="off" placeholder="192.168.1.50" value={link.host} onChange={(event) => change({ link: { ...link, host: event.target.value } })} />
          </Field>
          <Field label={t("connect-port")} help={portOk ? undefined : <span className="warn">{t("settings-thumbs-port-bad")}</span>}>
            <input inputMode="numeric" aria-invalid={!portOk} value={port} onChange={(event) => setPort(event.target.value)} />
          </Field>
          <Field label={t("camera-address")} help={link.wire === "sony" ? t("camera-address-sony") : undefined}>
            <select disabled={link.wire === "sony"} value={link.address} onChange={(event) => change({ link: { ...link, address: Number(event.target.value) } })}>
              {NUMBERS.slice(0, 7).map((n) => (
                <option key={n}>{n}</option>
              ))}
            </select>
          </Field>
          <Field label={t("camera-first-preset")} help={t("camera-first-preset-help")}>
            <select value={link.firstPreset} onChange={(event) => change({ link: { ...link, firstPreset: Number(event.target.value) } })}>
              <option>0</option>
              <option>1</option>
            </select>
          </Field>
          <Field label={t("camera-tally-input")} help={t("camera-tally-input-help")}>
            <InputSelect value={camera.tallyInput} inputs={inputs} none={t("camera-tally-none")} onChange={(tallyInput) => change({ tallyInput })} />
          </Field>
          <label className="check camera-green">
            <input type="checkbox" checked={camera.green} onChange={(event) => change({ green: event.target.checked })} />
            {t("camera-green")}
          </label>
        </>
      )}
      <fieldset className="span-2 camera-presets">
        <legend>{t("camera-presets")}</legend>
        {link.type === "vmix" && <p className="muted">{t("camera-presets-vmix-help")}</p>}
        {NUMBERS.map((number) => {
          const now = camera.presets.find((p) => p.number === number);
          return (
            <div key={number}>
              <input
                aria-label={t("camera-preset-name", { number })}
                placeholder={t("ptz-recall", { number })}
                maxLength={50}
                value={now?.name ?? ""}
                onChange={(event) => preset(number, { name: event.target.value })}
              />
              {link.type === "vmix" && <InputSelect value={now?.input ?? null} inputs={inputs} none={t("camera-preset-empty")} onChange={(input) => preset(number, { input })} />}
            </div>
          );
        })}
      </fieldset>
      <fieldset className="span-2 camera-track">
        <legend>{t("track-title")}</legend>
        <Field label={t("track-picture")} help={t("track-picture-help")}>
          <input
            spellCheck={false}
            autoComplete="off"
            maxLength={500}
            placeholder="rtsp://192.168.1.50/1"
            value={camera.track.picture}
            onChange={(event) => change({ track: { ...camera.track, picture: event.target.value } })}
          />
        </Field>
        <TrackChoices
          {...camera.track}
          presets={NUMBERS.map((number) => ({ number, name: camera.presets.find((p) => p.number === number)?.name ?? "" }))}
          onChange={(edit) => change({ track: { ...camera.track, ...edit } })}
        />
        {link.type === "visca" && !camera.tallyInput && <p className="muted">{t("track-needs-tally")}</p>}
        <p className="muted">{t("track-privacy")}</p>
      </fieldset>
      <div className="dialog-actions span-2">
        <button type="button" onClick={props.onCancel}>
          {t("action-cancel")}
        </button>
        <button className="primary" disabled={!portOk}>
          {t("camera-save")}
        </button>
      </div>
    </form>
  );
}
