import { useEffect, useState } from "react";
import type { PlanBackend } from "../shared/backend";
import type { AllowError } from "../shared/bindings/AllowError";
import type { ConnectionView } from "../shared/bindings/ConnectionView";
import type { TickerView } from "../shared/bindings/TickerView";
import type { TitlesView } from "../shared/bindings/TitlesView";
import { t } from "../shared/i18n";
import { ConnectIcon, WarningIcon } from "../shared/icons";
import { Modal } from "../shared/ui";

/**
 * Hỏi trước khi gửi lệnh tới một vMix thật. Hộp này chỉ mở được từ cửa sổ app, và lõi kiểm lại đúng
 * máy đang hiện ở đây trước khi mở khóa.
 */
export function AllowVmixDialog({ backend, connection, onClose }: { backend: PlanBackend; connection: ConnectionView; onClose: () => void }) {
  // Giữ nguyên máy lúc mở hộp. Đổi máy giữa chừng thì lõi từ chối.
  const [seen] = useState(connection);
  const [error, setError] = useState<AllowError | null>(null);
  const [titles, setTitles] = useState<TitlesView | null>(null);
  const [ticker, setTicker] = useState<TickerView | null>(null);
  const [pause, setPause] = useState(true);
  useEffect(() => backend.watchTitles(setTitles), [backend]);
  useEffect(() => backend.watchTicker(setTicker), [backend]);
  const vmix = connection.vmix ?? seen.vmix!;
  const program = vmix.inputs.find((input) => input.number === vmix.program);
  const active = titles?.titles.filter(({ target }) => target.on) ?? [];
  const waiting = active.length + (ticker?.title ? 1 : 0);
  // Chưa biết có title nào đang chờ thì chưa cho bấm, vì mở khóa xong chúng được gửi ngay.
  const known = titles !== null && ticker !== null;

  const allow = async () => {
    setError(null);
    try {
      if (pause) {
        for (const { target } of active) await backend.titleEdit({ type: "on", id: target.id, on: false });
        if (ticker?.title) await backend.setTickerTitle(null);
      }
      await backend.allowVmix({ host: seen.host, port: seen.port, version: parseInt(vmix.version, 10) || 0 });
      onClose();
    } catch (reason) {
      setError(typeof reason === "string" ? (reason as AllowError) : "changed");
    }
  };

  return (
    <Modal
      title={t("allow-title")}
      onClose={onClose}
      footer={
        <>
          <button type="button" className="primary" onClick={onClose}>
            {t("allow-keep")}
          </button>
          <button type="button" disabled={!known} onClick={() => void allow()}>
            <ConnectIcon aria-hidden />
            {t("allow-submit", { host: seen.host })}
          </button>
        </>
      }
    >
      <div className="allow">
        <p>{t("allow-body")}</p>
        <dl>
          <dt>{t("allow-machine")}</dt>
          <dd>
            {seen.host}:{seen.port}
          </dd>
          <dt>{t("allow-version")}</dt>
          <dd>{t("status-vmix", { version: vmix.version, edition: vmix.edition })}</dd>
          <dt>{t("allow-program")}</dt>
          <dd>{program ? `${program.number} · ${program.title}` : t("tally-none")}</dd>
        </dl>
        {(vmix.recording || vmix.streaming) && (
          <p className="warn">
            <WarningIcon aria-hidden />
            {t(vmix.streaming ? "allow-streaming" : "allow-recording")}
          </p>
        )}
        {waiting > 0 && (
          <label className="check">
            <input type="checkbox" checked={pause} onChange={(event) => setPause(event.target.checked)} />
            {t("allow-titles", { count: waiting })}
          </label>
        )}
        <p className="muted">{t("allow-help")}</p>
        {error && (
          <p className="warn" role="alert">
            <WarningIcon aria-hidden />
            {t(`allow-error-${error}`)}
          </p>
        )}
      </div>
    </Modal>
  );
}
