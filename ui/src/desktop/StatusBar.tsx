import type { VmixState } from "../shared/bindings/VmixState";
import type { WebView } from "../shared/bindings/WebView";
import { length } from "../shared/format";
import { t } from "../shared/i18n";
import { RecordIcon, ShortcutsIcon, StayAwakeIcon, StreamIcon, TabletIcon } from "../shared/icons";

interface Props {
  plan: { total: number; cues: number } | null;
  vmix: VmixState | null;
  live: boolean;
  stale: boolean;
  /** Lệnh đang được gửi tới một vMix thật. */
  real: boolean;
  web: WebView | null;
  awake: boolean;
  /** Phím tắt vMix đang bị tắt. */
  keysOff: boolean;
}

export function StatusBar({ plan, vmix, live, stale, real, web, awake, keysOff }: Props) {
  return (
    <footer className="statusbar">
      {plan && (
        <>
          <b>{t("status-total", { total: length(plan.total) })}</b>
          <span>{t("status-cues", { count: plan.cues })}</span>
        </>
      )}
      {real && (
        <span className="warn" title={t("status-real-help")}>
          {t("status-real")}
        </span>
      )}
      {vmix && <VmixStatus vmix={vmix} live={live} stale={stale} />}
      {web?.settings.enabled && (
        <span className={web.error ? "warn web-chip" : "web-chip"} title={web.addresses[0]?.url}>
          <TabletIcon aria-hidden />
          {web.error ? t(`web-error-${web.error}`, { port: String(web.settings.port) }) : t("status-web", { count: web.devices })}
        </span>
      )}
      {awake && (
        <span className="web-chip">
          <StayAwakeIcon aria-hidden />
          {t("status-awake")}
        </span>
      )}
      {keysOff && (
        <span className="web-chip">
          <ShortcutsIcon aria-hidden />
          {t("keys-off")}
        </span>
      )}
    </footer>
  );
}

function VmixStatus({ vmix, live, stale }: { vmix: VmixState; live: boolean; stale: boolean }) {
  return (
    <>
      <span>{t("status-vmix", { version: vmix.version, edition: vmix.edition })}</span>
      <span>{t("status-inputs", { count: vmix.inputs.length })}</span>
      {!stale &&
        (live ? (
          <span>{t("status-live")}</span>
        ) : (
          <span className="warn" title={t("status-polling-help")}>
            {t("status-polling")}
          </span>
        ))}
      {/* Mất kết nối thì không biết vMix còn ghi hay không, nên không hiện. */}
      <span className="outputs" hidden={stale}>
        {vmix.recording && (
          <span className="tag" data-tally="program" title={t("status-recording-help")}>
            <RecordIcon aria-hidden />
            {t("status-recording")}
          </span>
        )}
        {vmix.streaming && (
          <span className="tag" title={t("status-streaming-help")}>
            <StreamIcon aria-hidden />
            {t("status-streaming")}
          </span>
        )}
        {vmix.fadeToBlack && (
          <span className="tag warn" title={t("status-ftb-help")}>
            {t("status-ftb")}
          </span>
        )}
      </span>
    </>
  );
}
