import { useEffect, useState } from "react";
import type { PlanBackend } from "../shared/backend";
import type { DeckModel } from "../shared/bindings/DeckModel";
import type { DeckOptions } from "../shared/bindings/DeckOptions";
import type { DeckPageKind } from "../shared/bindings/DeckPageKind";
import type { DeckPreview } from "../shared/bindings/DeckPreview";
import type { WebView } from "../shared/bindings/WebView";
import { t } from "../shared/i18n";
import { PreviousCueIcon, NextCueIcon, WarningIcon } from "../shared/icons";
import { Field, IconButton } from "../shared/ui";

export const MODELS: DeckModel[] = ["mini", "standard", "xl", "plus", "plusXl"];
const PAGES: DeckPageKind[] = ["cue", "play", "replay", "ptz", "ovl", "cat", "ctrl"];
/** 5–60 giây, mặc định 10 (FR-76). */
const WARN = [5, 10, 15, 20, 30, 45, 60];

export interface CompanionChoice extends DeckOptions {
  /** Địa chỉ Companion sẽ gọi. `null` là chưa chọn, dùng địa chỉ trên máy này. */
  base: string | null;
  writePin: boolean;
  pin: string;
}
export const COMPANION_DEFAULT: CompanionChoice = { model: "standard", pages: PAGES, warnSeconds: 10, base: null, writePin: false, pin: "" };

/** App chỉ giữ PIN dạng băm, nên muốn ghi vào file thì người dùng phải gõ lại. */
export const companionReady = ({ pages, writePin, pin }: CompanionChoice) => pages.length > 0 && (!writePin || /^\d{4,8}$/.test(pin));

export const localAddress = (web: WebView | null) => `http://127.0.0.1:${web?.settings.port ?? 8570}`;

/** Thẻ Companion của màn xuất (UC-21): chọn mẫu, chọn trang, xem trước. */
export function CompanionExport(props: { backend: PlanBackend; web: WebView | null; choice: CompanionChoice; badPin: boolean; onChange: (choice: CompanionChoice) => void }) {
  const { backend, web, choice, badPin } = props;
  const { model, pages, warnSeconds } = choice;
  const change = (part: Partial<CompanionChoice>) => props.onChange({ ...choice, ...part });
  const [page, setPage] = useState(0);
  // Giữ số trang đi cùng ảnh, để tên trang không đổi trước ảnh khi lật nhanh.
  const [shown, setShown] = useState<{ preview: DeckPreview; page: number } | null>(null);
  const preview = shown?.preview ?? null;
  const wanted = JSON.stringify([model, pages, warnSeconds, page]);
  useEffect(() => {
    // Bấm nhanh thì trả lời của lần trước có thể về sau, không được đè lên lần mới.
    let current = true;
    void backend.companionPreview({ model, pages, warnSeconds }, page).then((next) => {
      if (!current || !next) return;
      const last = Math.max(0, next.pages.length - 1);
      if (page > last) setPage(last);
      setShown({ preview: next, page: Math.min(page, last) });
    });
    return () => void (current = false);
  }, [backend, wanted]);
  const local = localAddress(web);
  const remote = web?.running && web.settings.lan ? web.addresses.map(({ url }) => url.replace(/\/$/, "")) : [];
  const count = preview?.pages.length ?? 0;
  return (
    <div className="companion">
      <p>{t("companion-help", { version: preview?.companion ?? "" })}</p>
      {web && !web.running && (
        <p className="warn score-note" role="status">
          <WarningIcon aria-hidden />
          {t("companion-web-off")}
        </p>
      )}
      <div className="companion-columns">
        <div className="companion-options">
          <Field label={t("companion-model")}>
            <select
              value={model}
              onChange={(event) => {
                change({ model: event.target.value as DeckModel });
                setPage(0);
              }}
            >
              {MODELS.map((value) => (
                <option key={value} value={value}>
                  {t(`companion-model-${value}`)}
                </option>
              ))}
            </select>
          </Field>
          <fieldset className="field">
            <legend>{t("companion-pages")}</legend>
            <div className="export-columns">
              {PAGES.map((kind) => {
                const none = kind === "ptz" && preview !== null && !preview.ptz;
                return (
                  <label key={kind} className="check" title={none ? t("companion-no-ptz") : undefined}>
                    <input
                      type="checkbox"
                      disabled={none}
                      checked={pages.includes(kind) && !none}
                      onChange={(event) => change({ pages: event.target.checked ? [...pages, kind] : pages.filter((one) => one !== kind) })}
                    />
                    {t(`deck-page-${kind}`)}
                  </label>
                );
              })}
            </div>
            {preview && !preview.ptz && <small>{t("companion-no-ptz")}</small>}
          </fieldset>
          <Field label={t("companion-warn")}>
            <select value={warnSeconds} onChange={(event) => change({ warnSeconds: Number(event.target.value) })}>
              {WARN.map((seconds) => (
                <option key={seconds} value={seconds}>
                  {t("deck-seconds", { seconds })}
                </option>
              ))}
            </select>
          </Field>
          <Field label={t("companion-address")} help={remote.length === 0 ? t("companion-lan-off") : undefined}>
            <select value={choice.base ?? local} onChange={(event) => change({ base: event.target.value })}>
              <option value={local}>{t("companion-address-local", { url: local })}</option>
              {remote.map((url) => (
                <option key={url} value={url}>
                  {url}
                </option>
              ))}
            </select>
          </Field>
          <fieldset className="field companion-pin">
            <legend>{t("companion-pin")}</legend>
            <label className="check">
              <input type="radio" name="companion-pin" checked={!choice.writePin} onChange={() => change({ writePin: false, pin: "" })} />
              {t("companion-pin-blank")}
            </label>
            {!choice.writePin && <small>{t("companion-pin-blank-help")}</small>}
            <label className="check">
              <input type="radio" name="companion-pin" checked={choice.writePin} onChange={() => change({ writePin: true })} />
              {t("companion-pin-write")}
            </label>
            {choice.writePin && (
              <>
                <p className="warn score-note" role="alert">
                  <WarningIcon aria-hidden />
                  {t("companion-pin-write-help")}
                </p>
                <Field label={t("companion-pin-value")} help={badPin ? <span className="warn">{t("companion-pin-bad")}</span> : undefined}>
                  <input type="password" inputMode="numeric" autoComplete="off" maxLength={8} aria-invalid={badPin} value={choice.pin} onChange={(event) => change({ pin: event.target.value.replace(/\D/g, "") })} />
                </Field>
              </>
            )}
          </fieldset>
        </div>
        <section className="companion-preview" aria-label={t("companion-preview")}>
          {shown && preview && count > 0 && (
            <>
              <header>
                <IconButton label={t("companion-previous")} disabled={page === 0} onClick={() => setPage((now) => Math.max(0, now - 1))}>
                  <PreviousCueIcon aria-hidden />
                </IconButton>
                <span>
                  <b>{preview.pages[shown.page]}</b>
                  <small>{t("companion-page", { number: shown.page + 1, total: count })}</small>
                </span>
                <IconButton label={t("companion-next")} disabled={page >= count - 1} onClick={() => setPage((now) => Math.min(count - 1, now + 1))}>
                  <NextCueIcon aria-hidden />
                </IconButton>
              </header>
              <Deck preview={preview} />
            </>
          )}
          {preview && preview.skipped > 0 && (
            <p className="warn score-note" role="status">
              <WarningIcon aria-hidden />
              {t("companion-skipped", { count: preview.skipped })}
            </p>
          )}
          <p className="muted">{t("companion-hold")}</p>
          {preview?.ptz && pages.includes("ptz") && (
            <p className="score-note companion-nudge">
              <WarningIcon aria-hidden />
              <span>{t("companion-nudge")}</span>
            </p>
          )}
          <p className="muted">{t("companion-import")}</p>
        </section>
      </div>
    </div>
  );
}

/** Đúng những ảnh sẽ nằm trên deck, theo hàng và cột của mẫu đã chọn. */
function Deck({ preview }: { preview: DeckPreview }) {
  const { rows, columns, keys } = preview;
  const cells = Array.from({ length: rows * columns }, (_, index) => ({ row: Math.floor(index / columns), column: index % columns }));
  const strip = keys.filter((key) => key.row === rows);
  return (
    <div className="deck" style={{ gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))` }}>
      {cells.map(({ row, column }) => {
        const key = keys.find((one) => one.row === row && one.column === column);
        return (
          <span key={`${row}-${column}`} data-live={key?.live} title={key?.live ? t("companion-key-live") : undefined}>
            {key && <img src={key.picture} alt="" draggable={false} />}
          </span>
        );
      })}
      {strip.map((key) => (
        <span key={`knob-${key.column}`} className="deck-knob" title={t("companion-key-knob")} style={{ gridColumn: key.column + 1 }}>
          <img src={key.picture} alt="" draggable={false} />
          <i />
        </span>
      ))}
    </div>
  );
}
