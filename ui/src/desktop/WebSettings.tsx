import { useEffect, useState } from "react";
import type { PlanBackend } from "../shared/backend";
import type { QrPicture } from "../shared/bindings/QrPicture";
import type { WebView } from "../shared/bindings/WebView";
import { t } from "../shared/i18n";
import { PinIcon, WarningIcon } from "../shared/icons";
import { Field, Segmented } from "../shared/ui";

/** Nhóm Web Controller trong Cài đặt (UC-18). */
export function WebSettingsTab({ backend }: { backend: PlanBackend }) {
  const [view, setView] = useState<WebView | null>(null);
  useEffect(() => backend.watchWeb(setView), [backend]);
  if (!view) return null;
  const { settings, hasPin, running, error } = view;
  const change = (part: Partial<typeof settings>) => {
    const next = { ...settings, ...part };
    // Mở cổng mất một lúc, nên ô chọn đổi ngay theo tay, còn kết quả thì lõi báo sau.
    setView({ ...view, settings: next });
    void backend.setWeb(next);
  };
  return (
    <div className="web-settings">
      <p>{t("web-help")}</p>
      <PinForm backend={backend} hasPin={hasPin} />
      <label className="check" title={hasPin ? undefined : t("web-needs-pin")}>
        <input
          type="checkbox"
          disabled={!hasPin && !settings.enabled}
          checked={settings.enabled}
          onChange={(event) => change({ enabled: event.target.checked })}
        />
        {t("web-enable")}
      </label>
      <div className="setting">
        <div>
          <h3>{t("web-reach")}</h3>
          <p className="muted">{t(settings.lan ? "web-reach-lan-help" : "web-reach-local-help")}</p>
        </div>
        <Segmented
          label={t("web-reach")}
          value={settings.lan ? "lan" : "local"}
          options={[
            { value: "local", label: t("web-reach-local") },
            { value: "lan", label: t("web-reach-lan") },
          ]}
          onChange={(reach) => change({ lan: reach === "lan" })}
        />
      </div>
      <PortForm key={settings.port} port={settings.port} onChange={(port) => change({ port })} />

      <div role="status" className="web-status">
        {error ? (
          <div className="notice">
            <WarningIcon aria-hidden />
            <div>
              <strong>{t(`web-error-${error}`, { port: String(settings.port) })}</strong>
              <p>{t(`web-error-${error}-help`)}</p>
              {view.suggestedPort && (
                <button type="button" onClick={() => change({ port: view.suggestedPort! })}>
                  {t("web-use-port", { port: String(view.suggestedPort) })}
                </button>
              )}
            </div>
          </div>
        ) : running ? (
          <>
            <b>{t("web-running", { count: view.devices })}</b>
            {view.addresses.length === 0 && <p className="warn">{t("web-no-network")}</p>}
            <ul>
              {view.addresses.map(({ url, qr }, index) => (
                <li key={url}>
                  {index === 0 && qr && <Qr picture={qr} label={t("web-qr", { url })} />}
                  <code>{url}</code>
                </li>
              ))}
            </ul>
            <p className="muted">{t(settings.lan ? "web-open-help" : "web-local-only")}</p>
          </>
        ) : (
          <span className="muted">{t("web-off")}</span>
        )}
      </div>
    </div>
  );
}

/** Mã QR luôn đen trên trắng, vì nhiều camera không đọc được mã đảo màu. */
function Qr({ picture, label }: { picture: QrPicture; label: string }) {
  const edge = 4;
  const size = picture.size + 2 * edge;
  return (
    <svg className="qr" role="img" aria-label={label} viewBox={`${-edge} ${-edge} ${size} ${size}`} shapeRendering="crispEdges">
      <rect x={-edge} y={-edge} width={size} height={size} fill="#fff" />
      <path d={picture.path} fill="#000" />
    </svg>
  );
}

function PinForm({ backend, hasPin }: { backend: PlanBackend; hasPin: boolean }) {
  const [pin, setPin] = useState("");
  const [result, setResult] = useState<"saved" | "failed" | null>(null);
  const valid = /^\d{4,8}$/.test(pin);
  return (
    <form
      className="thumb-form"
      onSubmit={async (event) => {
        event.preventDefault();
        if (!valid) return;
        const saved = await backend.setWebPin(pin);
        setResult(saved ? "saved" : "failed");
        if (saved) setPin("");
      }}
    >
      <Field
        label={t(hasPin ? "web-pin-new" : "web-pin")}
        help={
          <span className={result === "failed" ? "warn" : undefined}>
            {t(result ? `web-pin-${result}` : hasPin ? "web-pin-change-help" : "web-pin-help")}
          </span>
        }
      >
        <input
          type="password"
          inputMode="numeric"
          autoComplete="off"
          maxLength={8}
          aria-invalid={pin !== "" && !valid}
          value={pin}
          onChange={(event) => {
            setResult(null);
            setPin(event.target.value.replace(/\D/g, ""));
          }}
        />
      </Field>
      <button disabled={!valid}>
        <PinIcon aria-hidden />
        {t(hasPin ? "web-pin-change" : "web-pin-set")}
      </button>
    </form>
  );
}

function PortForm({ port, onChange }: { port: number; onChange: (port: number) => void }) {
  const [text, setText] = useState(String(port));
  const number = /^\d{1,5}$/.test(text.trim()) ? Number(text) : 0;
  const valid = number >= 1 && number <= 65535;
  return (
    <form
      className="thumb-form"
      onSubmit={(event) => {
        event.preventDefault();
        if (valid) onChange(number);
      }}
    >
      <Field label={t("web-port")} help={valid ? t("web-port-help") : <span className="warn">{t("settings-thumbs-port-bad")}</span>}>
        <input inputMode="numeric" aria-invalid={!valid} value={text} onChange={(event) => setText(event.target.value)} />
      </Field>
      <button disabled={!valid || number === port}>{t("settings-thumbs-apply")}</button>
    </form>
  );
}
