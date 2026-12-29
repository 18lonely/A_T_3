import { useState } from "react";
import type { TickerMode } from "./bindings/TickerMode";
import type { TickerOrder } from "./bindings/TickerOrder";
import type { TickerView } from "./bindings/TickerView";
import type { TitlesView } from "./bindings/TitlesView";
import { t } from "./i18n";
import { AddIcon, EditIcon, MoveDownIcon, MoveUpIcon, ScoreIcon, WarningIcon } from "./icons";
import { scoreError, type ScoreBackend } from "./score";
import { FieldRow, OverlayAddress, Preview, TitlePicker } from "./ScoreSetup";
import { TickerGraphic } from "./TickerGraphic";
import { IconButton, RemoveButton, Segmented } from "./ui";

/** Ticker (FR-64): các tin, thứ tự, cách chạy và nơi nhận. */
export function TickerDesk(props: {
  backend: ScoreBackend;
  view: TickerView;
  titles: TitlesView;
  address: string | null;
  onError: (title: string, body: string) => void;
}) {
  const { backend, view, titles, address, onError } = props;
  const { ticker } = view;
  const [text, setText] = useState("");
  const [editing, setEditing] = useState<{ id: string; text: string } | null>(null);
  const send = (order: TickerOrder) =>
    backend.tickerOrder(order).then(
      () => true,
      (error) => {
        onError(t("ticker-failed"), scoreError(error));
        return false;
      },
    );
  const target = view.title;
  const found = titles.inputs.find(({ input }) => input.key === target?.input.key);
  return (
    <div className="ticker-desk">
      <form
        className="ticker-add"
        onSubmit={async (event) => {
          event.preventDefault();
          if (text.trim() && (await send({ cmd: "add", text }))) setText("");
        }}
      >
        <input aria-label={t("ticker-new")} placeholder={t("ticker-new")} maxLength={300} value={text} onChange={(event) => setText(event.target.value)} />
        <button className="primary" disabled={!text.trim()}>
          <AddIcon aria-hidden />
          {t("ticker-add")}
        </button>
      </form>
      <ul className="ticker-list" aria-label={t("ticker-items")}>
        <li data-off={!ticker.withScore}>
          <input type="checkbox" aria-label={t("ticker-score")} checked={ticker.withScore} onChange={(event) => void send({ cmd: "score", on: event.target.checked })} />
          <span className="ticker-text">
            <ScoreIcon aria-hidden /> {view.score}
            <small>{t("ticker-score")}</small>
          </span>
        </li>
        {ticker.items.map((item, index) => (
          <li key={item.id} data-off={!item.on}>
            <input type="checkbox" aria-label={t("ticker-show", { text: item.text })} checked={item.on} onChange={(event) => void send({ cmd: "show", id: item.id, on: event.target.checked })} />
            {editing?.id === item.id ? (
              <form
                className="ticker-edit"
                onSubmit={async (event) => {
                  event.preventDefault();
                  if (await send({ cmd: "edit", id: item.id, text: editing.text })) setEditing(null);
                }}
              >
                <input autoFocus aria-label={t("ticker-text")} maxLength={300} value={editing.text} onChange={(event) => setEditing({ id: item.id, text: event.target.value })} onKeyDown={(event) => event.key === "Escape" && (event.stopPropagation(), event.preventDefault(), setEditing(null))} />
                <button className="primary" disabled={!editing.text.trim()}>
                  {t("ticker-save")}
                </button>
                <button type="button" onClick={() => setEditing(null)}>
                  {t("action-cancel")}
                </button>
              </form>
            ) : (
              <>
                <span className="ticker-text">
                  {item.text}
                  {!item.on && <small>{t("ticker-off")}</small>}
                </span>
                <span className="ticker-tools">
                  <IconButton label={t("ticker-up", { text: item.text })} disabled={index === 0} onClick={() => void send({ cmd: "shift", id: item.id, by: -1 })}>
                    <MoveUpIcon aria-hidden />
                  </IconButton>
                  <IconButton label={t("ticker-down", { text: item.text })} disabled={index === ticker.items.length - 1} onClick={() => void send({ cmd: "shift", id: item.id, by: 1 })}>
                    <MoveDownIcon aria-hidden />
                  </IconButton>
                  <IconButton label={t("ticker-edit", { text: item.text })} onClick={() => setEditing({ id: item.id, text: item.text })}>
                    <EditIcon aria-hidden />
                  </IconButton>
                  <RemoveButton label={t("ticker-remove", { text: item.text })} onRemove={() => void send({ cmd: "remove", id: item.id })} />
                </span>
              </>
            )}
          </li>
        ))}
      </ul>
      {ticker.items.length === 0 && <p className="muted">{t("ticker-empty")}</p>}

      <section className="ticker-options">
        <Segmented label={t("ticker-mode")} value={ticker.mode} options={(["scroll", "flip"] as TickerMode[]).map((value) => ({ value, label: t(`ticker-mode-${value}`) }))} onChange={(mode) => void send({ cmd: "mode", mode })} />
        {ticker.mode === "scroll" ? (
          <label>
            {t("ticker-speed")}
            <select value={closest(SPEEDS, ticker.speed)} onChange={(event) => void send({ cmd: "speed", speed: Number(event.target.value) })}>
              {SPEEDS.map((speed) => (
                <option key={speed} value={speed}>
                  {t(`ticker-speed-${speed}`)}
                </option>
              ))}
            </select>
          </label>
        ) : (
          <label>
            {t("ticker-seconds")}
            <select value={closest(SECONDS, ticker.seconds)} onChange={(event) => void send({ cmd: "seconds", seconds: Number(event.target.value) })}>
              {SECONDS.map((seconds) => (
                <option key={seconds} value={seconds}>
                  {t("deck-seconds", { seconds })}
                </option>
              ))}
            </select>
          </label>
        )}
      </section>
      <Preview>
        <TickerGraphic data={{ lines: view.lines, mode: ticker.mode, speed: ticker.speed, seconds: ticker.seconds, now: view.now }} />
      </Preview>

      <section className="ticker-title">
        <h3>{t("ticker-to-title")}</h3>
        {target ? (
          <div className="score-title">
            <header>
              <b>{target.input.title || t("input-number", { number: target.input.number })}</b>
              <RemoveButton label={t("ticker-title-remove")} onRemove={() => void backend.setTickerTitle(null)} />
            </header>
            <div className="score-map">
              <FieldRow label={t("ticker-field")} value={target.name} kind="text" title={found} onChange={(name) => void backend.setTickerTitle({ ...target, name })} />
            </div>
            {view.problem && (
              <p className="warn score-note" role="alert">
                <WarningIcon aria-hidden />
                {scoreError(view.problem)}
              </p>
            )}
          </div>
        ) : (
          <TitlePicker
            label={t("score-titles-add")}
            inputs={titles.inputs}
            onPick={(input) => {
              const fields = titles.inputs.find((one) => one.input.key === input.key)?.fields ?? [];
              void backend.setTickerTitle({ input, name: fields.find(({ kind }) => kind === "text")?.name ?? "" });
            }}
          />
        )}
      </section>
      <OverlayAddress address={address} path="/ticker/overlay" note={t("ticker-feeds", { rss: "/ticker/feed.rss", json: "/ticker/data" })} />
    </div>
  );
}

const SPEEDS = [60, 120, 200, 320];
const SECONDS = [3, 6, 10, 15, 30];
/** API đặt được số bất kỳ, còn ở đây chỉ có vài nấc. */
const closest = (list: number[], value: number) => list.reduce((best, one) => (Math.abs(one - value) < Math.abs(best - value) ? one : best));
