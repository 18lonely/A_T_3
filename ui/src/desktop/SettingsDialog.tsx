import { useEffect, useState, type ReactNode } from "react";
import type { PlanBackend } from "../shared/backend";
import type { ConnectionView } from "../shared/bindings/ConnectionView";
import type { Found } from "../shared/bindings/Found";
import type { PlanDefaults } from "../shared/bindings/PlanDefaults";
import type { Settings } from "../shared/bindings/Settings";
import type { Theme } from "../shared/bindings/Theme";
import type { ThumbSettings } from "../shared/bindings/ThumbSettings";
import type { TrialError } from "../shared/bindings/TrialError";
import type { VmixError } from "../shared/bindings/VmixError";
import { baseName, today } from "../shared/format";
import { t } from "../shared/i18n";
import { BusyIcon, ConnectIcon, DisconnectIcon, ExportIcon, LogIcon, OpenIcon, PinIcon, RefreshIcon, ShowInfoIcon } from "../shared/icons";
import { PlayFields } from "./PlayFields";
import { ShortcutsTable } from "./Shortcuts";
import { TallySettings } from "./TallySettings";
import { WebSettingsTab } from "./WebSettings";
import { useThumbCount, useThumbSource } from "../shared/thumbs";
import { Field, Modal, Segmented, Tabs, useStored } from "../shared/ui";

/** Chỉ có các nhóm đã có tính năng đứng sau. Camera, MIDI và joystick có hộp thoại riêng (S14). */
const TABS = ["general", "vmix", "play", "tally", "thumbs", "web", "keys", "log"] as const;
export type SettingsTab = (typeof TABS)[number];
const REFRESH = [30, 60, 120, 300, 600];

interface Props {
  /** Mở thẳng một nhóm. Để trống thì mở nhóm xem lần trước. */
  tab?: SettingsTab;
  backend: PlanBackend;
  connection: ConnectionView;
  /** Đang phát thì không đổi máy vMix. */
  /** vMix đang nối không được phép nhận lệnh. */
  locked: boolean;
  playing: boolean;
  theme: Theme;
  onTheme: (theme: Theme) => void;
  vmixKeys: boolean;
  onVmixKeys: (on: boolean) => void;
  /** `null` khi chưa mở kế hoạch. */
  onOpenInfo: (() => void) | null;
  onOpenLog: () => void;
  onAllow: () => void;
  onClose: () => void;
}

export function SettingsDialog(props: Props) {
  const { backend, connection } = props;
  const [last, setLast] = useStored<SettingsTab>("settings-tab", "general");
  const [tab, setTab] = useState(props.tab ?? last);
  const [settings, setSettings] = useState<Settings | null>(null);
  useEffect(() => void backend.settings().then(setSettings), [backend]);

  return (
    <Modal
      wide
      title={t("settings-title")}
      onClose={props.onClose}
      footer={
        <>
          <span className="muted settings-saved">{t("settings-saved")}</span>
          <button type="button" className="primary" onClick={props.onClose}>
            {t("action-close")}
          </button>
        </>
      }
    >
      <Tabs value={tab} onChange={(next) => (setTab(next), setLast(next))} options={TABS.map((value) => ({ value, label: t(`settings-tab-${value}`) }))} />
      <div className="settings" data-tab={tab}>
        {tab === "general" && <General backend={backend} theme={props.theme} onTheme={props.onTheme} />}
        {tab === "vmix" && settings && (
          <Vmix backend={backend} connection={connection} settings={settings} locked={props.locked} playing={props.playing} onAllow={props.onAllow} />
        )}
        {tab === "play" && settings && (
          <Play
            value={settings.newPlan}
            onOpenInfo={props.onOpenInfo}
            onChange={(newPlan) => {
              setSettings({ ...settings, newPlan });
              void backend.setPlanDefaults(newPlan);
            }}
          />
        )}
        {tab === "thumbs" && settings && (
          <Thumbs
            backend={backend}
            value={settings.thumbs}
            onChange={(thumbs) => {
              setSettings({ ...settings, thumbs });
              void backend.setThumbs(thumbs);
            }}
          />
        )}
        {tab === "tally" && <TallySettings backend={backend} inputs={connection.vmix?.inputs ?? null} />}
        {tab === "web" && <WebSettingsTab backend={backend} />}
        {tab === "keys" && <ShortcutsTable on={props.vmixKeys} onChange={props.onVmixKeys} />}
        {tab === "log" && <Log backend={backend} onOpenLog={props.onOpenLog} />}
      </div>
    </Modal>
  );
}

const Row = ({ label, help, children }: { label: string; help?: string; children: ReactNode }) => (
  <div className="setting">
    <div>
      <h3>{label}</h3>
      {help && <p className="muted">{help}</p>}
    </div>
    <div className="setting-value">{children}</div>
  </div>
);

function General({ backend, theme, onTheme }: Pick<Props, "backend" | "theme" | "onTheme">) {
  const [version, setVersion] = useState("");
  useEffect(() => void backend.version().then(setVersion), [backend]);
  return (
    <>
      <Row label={t("settings-theme")}>
        <Segmented
          label={t("settings-theme")}
          value={theme}
          options={[
            { value: "dark", label: t("settings-theme-dark") },
            { value: "light", label: t("settings-theme-light") },
          ]}
          onChange={onTheme}
        />
      </Row>
      <Row label={t("settings-close")} help={t("settings-close-help")}>
        {null}
      </Row>
      <Row label={t("app-name")}>{version && t("settings-version", { version })}</Row>
    </>
  );
}

type Check = "busy" | Found | { error: VmixError; address: string } | null;

function Vmix(props: { backend: PlanBackend; connection: ConnectionView; settings: Settings; locked: boolean; playing: boolean; onAllow: () => void }) {
  const { backend, connection, locked, playing, onAllow } = props;
  const [host, setHost] = useState(connection.host || props.settings.vmix.host);
  const [port, setPort] = useState(String(props.settings.vmix.port));
  const [check, setCheck] = useState<Check>(null);
  // Cổng sai định dạng gửi thành 0 để lõi báo cùng một lỗi địa chỉ.
  const number = /^\d{1,5}$/.test(port.trim()) && Number(port) <= 65535 ? Number(port) : 0;
  const failed = (error: unknown) => setCheck({ error: error as VmixError, address: `${host.trim()}:${port.trim()}` });
  const test = async () => {
    setCheck("busy");
    await backend.checkVmix(host, number).then(setCheck, failed);
  };
  const connect = () => {
    setCheck(null);
    backend.connect(host, number).catch(failed);
  };
  const { phase, vmix, mock } = connection;
  const connected = phase === "connected" && vmix;

  return (
    <>
      <Row label={t("settings-vmix-status")}>
        <div className="vmix-status" role="status">
          <b>{t(connection.lostAt ? "phase-lost" : `phase-${phase}`, { host: connection.host })}</b>
          {connected && <span>{t("status-vmix", { version: vmix.version, edition: vmix.edition })}</span>}
          {connected && <span>{t(locked ? "settings-vmix-no-commands" : vmix.simulated ? "settings-vmix-simulated" : "settings-vmix-real")}</span>}
          {connected && <span>{t(connection.liveTally ? "settings-vmix-tally-live" : "settings-vmix-tally-polling")}</span>}
          {connected && locked && !vmix.simulated && (
            <button type="button" disabled={playing} title={playing ? t("allow-error-playing") : undefined} onClick={onAllow}>
              <PinIcon aria-hidden />
              {t("allow-open")}
            </button>
          )}
          {connection.allowed && (
            <button type="button" title={t("lock-help")} onClick={() => void backend.lockVmix()}>
              <PinIcon aria-hidden />
              {t("lock-vmix")}
            </button>
          )}
          {mock && <span>{t("settings-vmix-mock")}</span>}
          {!connected && connection.error && (
            <span className="warn">
              {t(`error-${connection.error.code}-help`)} {t("retrying-body")}
            </span>
          )}
        </div>
      </Row>
      <form
        className="vmix-form"
        noValidate
        onSubmit={(event) => {
          event.preventDefault();
          if (!playing) connect();
        }}
      >
        <Field label={t("connect-host")}>
          <input
            spellCheck={false}
            autoComplete="off"
            placeholder={t("connect-host-example")}
            value={host}
            onChange={(e) => setHost(e.target.value)}
          />
        </Field>
        <Field label={t("connect-port")}>
          <input inputMode="numeric" value={port} onChange={(e) => setPort(e.target.value)} />
        </Field>
        <div className="actions">
          <button className="primary" disabled={playing} title={playing ? t("settings-vmix-locked") : undefined}>
            <ConnectIcon aria-hidden />
            {t("connect-submit")}
          </button>
          <button
            type="button"
            disabled={check === "busy" || mock !== null}
            title={t(mock ? "settings-vmix-check-mock" : "settings-vmix-check-help")}
            onClick={() => void test()}
          >
            {check === "busy" ? <BusyIcon aria-hidden /> : <RefreshIcon aria-hidden />}
            {t(check === "busy" ? "settings-vmix-checking" : "settings-vmix-check")}
          </button>
          {phase !== "idle" && !mock && (
            <button type="button" disabled={playing} onClick={() => void backend.disconnect()}>
              <DisconnectIcon aria-hidden />
              {t("connect-disconnect")}
            </button>
          )}
        </div>
        {playing && <p className="muted">{t("settings-vmix-locked")}</p>}
        {check && check !== "busy" && (
          <p className={"error" in check ? "warn" : undefined} role="status">
            {"error" in check
              ? `${t(`error-${check.error.code}`, { address: check.address })}. ${t(`error-${check.error.code}-help`)}`
              : check.simulated
                ? t("settings-vmix-found-simulated", { count: check.inputs })
                : t("settings-vmix-found", { version: check.version, edition: check.edition, count: check.inputs })}
          </p>
        )}
      </form>
      <TrialPack backend={backend} ready={connected !== false && connected !== null} />
    </>
  );
}

/** Gói để gửi về sau khi thử với vMix thật. Không tự gửi đi đâu, chỉ ghi ra file. */
function TrialPack({ backend, ready }: { backend: PlanBackend; ready: boolean }) {
  const [message, setMessage] = useState<{ text: string; bad?: boolean } | null>(null);
  const [busy, setBusy] = useState(false);
  const save = async () => {
    const path = await backend.pickSave(t("settings-trial-name", { day: today() }), "zip");
    if (!path) return;
    const file = baseName(path);
    setBusy(true);
    try {
      await backend.exportTrial(path);
      setMessage({ text: t("settings-trial-done", { file }) });
    } catch (error) {
      const { kind, error: cause } = error as TrialError;
      setMessage({ bad: true, text: `${t("file-save-failed", { file })}. ${t(kind === "vmix" ? `error-${cause.code}-help` : `file-${cause.code}`)}` });
    }
    setBusy(false);
  };
  return (
    <Row label={t("settings-trial")} help={t("settings-trial-help")}>
      <button type="button" disabled={!ready || busy} title={ready ? undefined : t("settings-trial-need")} onClick={() => void save()}>
        {busy ? <BusyIcon aria-hidden /> : <ExportIcon aria-hidden />}
        {t("settings-trial-export")}
      </button>
      {message && (
        <p className={message.bad ? "warn" : undefined} role="status">
          {message.text}
        </p>
      )}
    </Row>
  );
}

function Play(props: { value: PlanDefaults; onChange: (value: PlanDefaults) => void; onOpenInfo: (() => void) | null }) {
  return (
    <>
      <div className="settings-note">
        <p>{t("settings-play-help")}</p>
        {props.onOpenInfo && (
          <button type="button" onClick={props.onOpenInfo}>
            <ShowInfoIcon aria-hidden />
            {t("settings-play-open-info")}
          </button>
        )}
      </div>
      <div className="play-fields">
        <PlayFields value={props.value} onChange={(change) => props.onChange({ ...props.value, ...change })} />
      </div>
    </>
  );
}

function Thumbs(props: { backend: PlanBackend; value: ThumbSettings; onChange: (value: ThumbSettings) => void }) {
  const { backend, value, onChange } = props;
  const source = useThumbSource();
  const count = useThumbCount();
  const [port, setPort] = useState(String(value.port));
  const [hint, setHint] = useStored<"show" | "hide">("thumb-hint", "show");
  const number = /^\d{1,5}$/.test(port.trim()) ? Number(port) : 0;
  const valid = number >= 1 && number <= 65535;
  const options = REFRESH.includes(value.refreshSeconds) ? REFRESH : [value.refreshSeconds, ...REFRESH];
  return (
    <>
      <Row label={t("settings-vmix-status")}>
        <span role="status">{t(`settings-thumbs-${source}`, { count })}</span>
        <button type="button" disabled={source === "off" || source === "mock"} onClick={() => void backend.refreshThumbs(null)}>
          <RefreshIcon aria-hidden />
          {t("settings-thumbs-search")}
        </button>
      </Row>
      <form
        className="thumb-form"
        onSubmit={(event) => {
          event.preventDefault();
          if (valid) onChange({ ...value, port: number });
        }}
      >
        <Field
          label={t("settings-thumbs-port")}
          help={valid ? t("settings-thumbs-port-help") : <span className="warn">{t("settings-thumbs-port-bad")}</span>}
        >
          <input inputMode="numeric" aria-invalid={!valid} value={port} onChange={(e) => setPort(e.target.value)} />
        </Field>
        <button disabled={!valid || number === value.port}>{t("settings-thumbs-apply")}</button>
      </form>
      <Row label={t("settings-thumbs-refresh")}>
        <select
          aria-label={t("settings-thumbs-refresh")}
          value={value.refreshSeconds}
          onChange={(e) => onChange({ ...value, refreshSeconds: Number(e.target.value) })}
        >
          {options.map((seconds) => (
            <option key={seconds} value={seconds}>
              {seconds % 60 === 0
                ? t("settings-thumbs-every-minutes", { minutes: seconds / 60 })
                : t("settings-thumbs-every", { seconds })}
            </option>
          ))}
        </select>
      </Row>
      <label className="check">
        <input type="checkbox" checked={hint === "show"} onChange={(e) => setHint(e.target.checked ? "show" : "hide")} />
        {t("settings-thumbs-hint")}
      </label>
    </>
  );
}

function Log({ backend, onOpenLog }: { backend: PlanBackend; onOpenLog: () => void }) {
  const [folder, setFolder] = useState("");
  const [failed, setFailed] = useState(false);
  useEffect(() => void backend.logDays().then(([folder]) => setFolder(folder)), [backend]);
  return (
    <>
      <Row label={t("log-place")} help={t("log-keep")}>
        <code className="log-folder">{folder}</code>
      </Row>
      <div className="actions">
        <button type="button" onClick={onOpenLog}>
          <LogIcon aria-hidden />
          {t("settings-log-open")}
        </button>
        <button type="button" onClick={() => void backend.openLogFolder().then(() => setFailed(false), () => setFailed(true))}>
          <OpenIcon aria-hidden />
          {t("log-open-folder")}
        </button>
      </div>
      {failed && <p className="warn">{t("log-open-folder-failed")}</p>}
    </>
  );
}
