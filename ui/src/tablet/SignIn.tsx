import { useEffect, useState } from "react";
import { t } from "../shared/i18n";
import { Logo } from "../shared/Logo";
import { BusyIcon, PinIcon } from "../shared/icons";
import type { SignInError, TabletBackend } from "./backend";

/** Nhập PIN một lần cho mỗi máy. Bàn phím số tự vẽ, vì bàn phím của máy che mất nửa màn hình. */
export function SignIn({ backend }: { backend: TabletBackend }) {
  const [pin, setPin] = useState("");
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<SignInError | null>(null);
  const [wait, setWait] = useState(0);
  useEffect(() => {
    if (wait <= 0) return;
    const timer = setTimeout(() => setWait(wait - 1), 1000);
    return () => clearTimeout(timer);
  }, [wait]);

  const press = (digit: string) => {
    setFailed(null);
    setPin((pin) => (pin + digit).slice(0, 8));
  };
  const submit = async () => {
    if (pin.length < 4 || busy || wait > 0) return;
    setBusy(true);
    const error = await backend.signIn(pin);
    setBusy(false);
    setPin("");
    setFailed(error);
    if (error?.error === "locked") setWait(error.seconds);
  };
  const message =
    wait > 0
      ? t("tablet-pin-locked", { seconds: wait })
      : failed?.error === "badPin"
        ? t("tablet-pin-wrong", { left: failed.left })
        : failed && failed.error !== "locked"
          ? t(`tablet-pin-${failed.error}`)
          : t("tablet-pin-help");
  return (
    <main className="sign-in">
      <form
        onSubmit={(event) => {
          event.preventDefault();
          void submit();
        }}
        onKeyDown={(event) => {
          if (/^\d$/.test(event.key)) press(event.key);
          else if (event.key === "Backspace") setPin(pin.slice(0, -1));
          else return;
          event.preventDefault();
        }}
      >
        <Logo />
        <h1>{t("app-name")}</h1>
        <output className="pin" aria-label={t("tablet-pin")}>
          {Array.from({ length: Math.max(4, pin.length) }, (_, index) => (
            <i key={index} data-on={index < pin.length} />
          ))}
        </output>
        <p className={failed || wait > 0 ? "warn" : "muted"} role="status">
          {message}
        </p>
        <div className="keypad">
          {["1", "2", "3", "4", "5", "6", "7", "8", "9"].map((digit) => (
            <button key={digit} type="button" onClick={() => press(digit)}>
              {digit}
            </button>
          ))}
          <button type="button" className="keypad-side" onClick={() => setPin("")}>
            {t("tablet-pin-clear")}
          </button>
          <button type="button" onClick={() => press("0")}>
            0
          </button>
          <button className="primary keypad-side" disabled={pin.length < 4 || busy || wait > 0}>
            {busy ? <BusyIcon aria-hidden /> : <PinIcon aria-hidden />}
            {t("tablet-pin-submit")}
          </button>
        </div>
      </form>
    </main>
  );
}
