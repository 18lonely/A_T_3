import { memo } from "react";
import type { Input } from "../shared/bindings/Input";
import type { ScanError } from "../shared/bindings/ScanError";
import type { ScanView } from "../shared/bindings/ScanView";
import { duration } from "../shared/format";
import { t } from "../shared/i18n";
import { AddIcon, BusyIcon, DoneIcon, DurationIcon, GROUP_ICONS, MoreIcon, StopIcon, WarningIcon } from "../shared/icons";
import { itemId, startDrag } from "./dnd";
import { Thumb } from "../shared/thumbs";
import { IconButton, Menu } from "../shared/ui";

/** Quét qua vMix được hay không là như nhau với mọi danh sách, trừ khi danh sách đang lên sóng. */
export interface Scanning {
  /** Lý do chung không quét được, `null` là được. */
  blocked: ScanError | null;
  view: ScanView | null;
  start: (input: Input, from: number, to: number) => void;
  stop: () => void;
}

interface Props {
  input: Input;
  scanning: Scanning;
  pictures: boolean;
  onAdd: ((id: string) => void) | null;
  canAdd: boolean;
}

/** Các mục của một Video List: ảnh, thời lượng, kéo vào cue, quét thời lượng (FR-13, FR-23). */
export const ListItems = memo(function ListItems({ input, scanning, pictures, onAdd, canAdd }: Props) {
  const { items } = input;
  const unknown = items.filter((item) => item.durationMs === null).length;
  const total = items.reduce((sum, item) => sum + (item.durationMs ?? 0), 0);
  const running = scanning.view?.key === input.key ? scanning.view : null;
  const onAir = input.tally === "program" || input.overlays.length > 0;
  const blocked = scanning.blocked ?? (scanning.view ? "busy" : onAir ? "onAir" : null);
  const why = blocked ? t(`scan-${blocked}`) : t("list-scan-help");
  const scan = (from: number, to: number) => scanning.start(input, from, to);

  return (
    <li className="list-items" data-pictures={pictures}>
      <div className="list-items-head">
        {unknown === 0 && <span>{t("list-total", { time: duration(total) })}</span>}
        {running ? (
          <>
            <span role="status" className="scanning">
              <BusyIcon aria-hidden />
              {t("list-scanning", { done: running.done, total: running.total })}
            </span>
            <button type="button" onClick={scanning.stop}>
              <StopIcon aria-hidden />
              {t("list-scan-stop")}
            </button>
          </>
        ) : (
          <button type="button" title={why} disabled={blocked !== null} onClick={() => scan(1, items.length)}>
            <DurationIcon aria-hidden />
            {t("list-scan-all")}
          </button>
        )}
        {/* Lý do phải đọc được mà không cần rê chuột (BR-32). */}
        {blocked && !running && unknown > 0 && (
          <p className="scan-blocked">
            <WarningIcon aria-hidden />
            {why}
          </p>
        )}
      </div>
      <ol>
        {items.map((item, index) => {
          const number = index + 1;
          const selected = input.selected === number;
          return (
            <li
              key={index}
              className="list-item"
              data-item-number={number}
              data-disabled={!item.enabled}
              draggable={onAdd !== null}
              title={onAdd ? t("list-item-drag") : undefined}
              onDragStart={(event) => startDrag(event, "input", itemId(input.key, number))}
            >
              <span className="number">{number}</span>
              {pictures && (
                <span className="picture">
                  <Thumb inputKey={item.key} fallback={<GROUP_ICONS.video aria-hidden />} />
                </span>
              )}
              <span className="name" title={item.enabled ? item.name : `${item.name}\n${t("list-item-disabled")}`}>
                {item.name}
              </span>
              <span className="mark" title={selected ? t("list-item-selected") : undefined}>
                {selected && <DoneIcon role="img" aria-label={t("list-item-selected")} aria-hidden={false} />}
              </span>
              <span className="time" title={item.durationMs === null ? t("list-item-unknown") : undefined}>
                {item.durationMs === null ? "–" : duration(item.durationMs)}
              </span>
              <Menu label={t("list-item-menu", { number })} className="icon-button" trigger={<MoreIcon aria-hidden />}>
                {blocked && <h4>{why}</h4>}
                <button type="button" disabled={blocked !== null} onClick={() => scan(number, number)}>
                  {t("list-scan-one")}
                </button>
                <button type="button" disabled={blocked !== null} onClick={() => scan(number, items.length)}>
                  {t("list-scan-from")}
                </button>
              </Menu>
              {onAdd && (
                <IconButton
                  label={canAdd ? t("list-item-add", { number }) : t("input-add-none")}
                  disabled={!canAdd}
                  onClick={() => onAdd(itemId(input.key, number))}
                >
                  <AddIcon aria-hidden />
                </IconButton>
              )}
            </li>
          );
        })}
      </ol>
    </li>
  );
}, (a, b) =>
  a.scanning === b.scanning &&
  a.pictures === b.pictures &&
  a.onAdd === b.onAdd &&
  a.canAdd === b.canAdd &&
  JSON.stringify(a.input) === JSON.stringify(b.input));
