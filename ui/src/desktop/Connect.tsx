import { useEffect, useState, type FormEvent } from "react";
import type { Backend } from "../shared/backend";
import type { ConnectionView } from "../shared/bindings/ConnectionView";
import type { VmixError } from "../shared/bindings/VmixError";
import { minute } from "../shared/format";
import { t } from "../shared/i18n";
import { BusyIcon, ConnectIcon, MockModeIcon, RefreshIcon, VmixIcon, WarningIcon } from "../shared/icons";

export function ConnectScreen(props: {
  view: ConnectionView;
  backend: Backend;
  /** Màn chào đang có nút chính của nó rồi, nên nút ở đây lùi thành nút phụ. */
  quiet: boolean;
  onOpenMock: () => void;
}) {
  const { view, backend } = props;
  const [host, setHost] = useState(view.host);
  const [port, setPort] = useState("8088");
  const [rejected, setRejected] = useState<VmixError | null>(null);

  // Điền lại máy dùng lần trước.
  useEffect(() => {
    void backend.settings().then(({ vmix }) => {
      setHost((current) => current || vmix.host);
      setPort(String(vmix.port));
    });
  }, [backend]);

  const connect = async (address: string, portText: string) => {
    setRejected(null);
    try {
      // Cổng sai định dạng gửi thành 0 để lõi báo cùng một lỗi địa chỉ.
      const number = /^\d{1,5}$/.test(portText.trim()) ? Number(portText) : 0;
      await backend.connect(address, number > 65535 ? 0 : number);
    } catch (error) {
      setRejected(error as VmixError);
    }
  };
  const submit = (event: FormEvent) => {
    event.preventDefault();
    void connect(host, port);
  };

  const busy = view.phase === "connecting";
  const error = rejected ?? view.error;
  const address = `${view.host}:${view.port}`;

  return (
    <form className="connect" onSubmit={submit} noValidate>
      <VmixIcon className="connect-mark" aria-hidden />
      <h2>{t("connect-title")}</h2>
      <p>{t("connect-hint")}</p>
      <div className="fields">
        <label>
          {t("connect-host")}
          <input
            autoFocus
            spellCheck={false}
            autoComplete="off"
            placeholder={t("connect-host-example")}
            value={host}
            onChange={(e) => setHost(e.target.value)}
          />
        </label>
        <label className="port">
          {t("connect-port")}
          <input inputMode="numeric" value={port} onChange={(e) => setPort(e.target.value)} />
        </label>
      </div>
      {error && (
        <div className="notice" role="alert" title={error.detail}>
          <WarningIcon aria-hidden />
          <div>
            <strong>{t(`error-${error.code}`, { address })}</strong>
            <p>
              {t(`error-${error.code}-help`)}
              {!rejected && ` ${t("retrying-body")}`}
            </p>
          </div>
        </div>
      )}
      <div className="actions">
        <button className={props.quiet ? undefined : "primary"} disabled={busy}>
          {busy ? <BusyIcon aria-hidden /> : <ConnectIcon aria-hidden />}
          {busy ? t("phase-connecting", { host: view.host }) : t("connect-submit")}
        </button>
        {view.phase === "idle" ? (
          <button type="button" onClick={() => void connect("127.0.0.1", port)}>
            {t("connect-local")}
          </button>
        ) : (
          <button type="button" onClick={() => void backend.disconnect()}>
            {t("connect-cancel")}
          </button>
        )}
      </div>
      <div className="connect-mock">
        <p>{t("mock-hint")}</p>
        <button type="button" onClick={props.onOpenMock}>
          <MockModeIcon aria-hidden />
          {t("mock-open")}
        </button>
      </div>
    </form>
  );
}

export function LostBanner({ view, backend }: { view: ConnectionView; backend: Backend }) {
  return (
    <div className="notice banner" role="alert" title={view.error?.detail}>
      <WarningIcon aria-hidden />
      <div>
        <strong>{t("lost-title", { time: minute(view.lostAt ?? Date.now()) })}</strong>
        <p>{t("lost-body")}</p>
      </div>
      <button onClick={() => void backend.retry()}>
        <RefreshIcon aria-hidden />
        {t("connect-retry")}
      </button>
      <button onClick={() => void backend.disconnect()}>{t("connect-change")}</button>
    </div>
  );
}
