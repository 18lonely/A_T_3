import { memo, useMemo } from "react";
import type { ConsoleBackend } from "./backend";
import type { Strip } from "./bindings/Strip";
import { decibels, Fader } from "./Fader";
import { t } from "./i18n";
import { EditIcon, MutedIcon, KeepIcon, UnmutedIcon, UnkeepIcon } from "./icons";
import { Meter } from "./levels";
import type { MixerModel, StripModel } from "./strips";
import { IconButton } from "./ui";

export interface MixerActions {
  level: (strip: Strip, level: number) => void;
  audible: (strip: Strip, on: boolean) => void;
  /** Ghim và sửa nhóm là sửa kế hoạch, nên máy tính bảng không có. */
  pin?: (id: string, on: boolean) => void;
  editGroup?: (id: string) => void;
}

/** Nối nút trên mixer với lõi. Lỗi báo qua `onError`. */
export const useMixerActions = (backend: ConsoleBackend, onError: (error: unknown) => void) =>
  useMemo(
    () => ({
      level: (strip: Strip, level: number) => void backend.setLevel(strip, level).catch(onError),
      audible: (strip: Strip, on: boolean) => void backend.setAudible(strip, on).catch(onError),
    }),
    [backend, onError],
  );

export function MixerStrips(props: { model: MixerModel; pins: string[]; disabled: boolean; actions: MixerActions }) {
  const { model, pins, disabled, actions } = props;
  const sections = [
    ["pinned", model.pinned],
    ["buses", model.buses],
    ["groups", model.groups],
    ["inputs", model.inputs],
  ] as const;
  return sections.map(
    ([name, strips]) =>
      strips.length > 0 && (
        <section key={name} className="strips" data-section={name} aria-label={t(`mixer-${name}`)}>
          <h3>{t(`mixer-${name}`)}</h3>
          <ul>
            {strips.map((strip) => (
              <MixerStrip key={strip.id} strip={strip} pinned={pins.includes(strip.id)} disabled={disabled} actions={actions} />
            ))}
          </ul>
        </section>
      ),
  );
}

const MixerStrip = memo(
  function MixerStrip(props: { strip: StripModel; pinned: boolean; disabled: boolean; actions: MixerActions }) {
    const { strip, pinned, actions } = props;
    const { name, group, off, muted } = strip;
    const disabled = props.disabled || group?.members.length === 0;
    const quiet = group && group.members.filter((input) => !group.heard.includes(input));
    return (
      <li className="strip" data-tally={strip.tally} data-off={off}>
        <span className="strip-name" title={name}>
          {strip.number !== null && <b>{strip.number}</b>} {name}
        </span>
        <div className="strip-body">
          <Fader
            label={t("mixer-fader", { name })}
            level={strip.level}
            disabled={disabled}
            onChange={(level) => actions.level(strip.strip, level)}
          />
          <Meter ids={strip.meters} />
        </div>
        <span className="strip-level">
          <b>{strip.level}</b>
          <small>{decibels(strip.level)} dB</small>
        </span>
        <button
          type="button"
          className="strip-sound"
          aria-pressed={off}
          disabled={disabled}
          title={t(off ? "mixer-on-help" : "mixer-off-help")}
          aria-label={t(off ? "mixer-on" : "mixer-off", { name })}
          onClick={() => actions.audible(strip.strip, off)}
        >
          {off ? <MutedIcon aria-hidden /> : <UnmutedIcon aria-hidden />}
          {t(off ? "mixer-is-off" : "mixer-is-on")}
        </button>
        {group ? (
          <span
            className="strip-note"
            title={[
              quiet!.length > 0 && t("mixer-group-quiet", { names: quiet!.map((input) => input.title).join(", ") }),
              group.missing > 0 && t("mixer-group-missing", { count: group.missing }),
            ]
              .filter(Boolean)
              .join("\n")}
            data-warn={group.missing > 0}
          >
            {t("mixer-group-heard", { heard: group.heard.length, count: group.members.length })}
          </span>
        ) : (
          muted && (
            <span className="strip-note" data-warn title={t("mixer-muted-help")}>
              {t("mixer-muted")}
            </span>
          )
        )}
        {(actions.pin || (group && actions.editGroup)) && (
          <span className="strip-tools">
            {actions.pin && (
              <IconButton
                label={t(pinned ? "mixer-unpin" : "mixer-pin", { name })}
                aria-pressed={pinned}
                onClick={() => actions.pin!(strip.id, !pinned)}
              >
                {pinned ? <UnkeepIcon aria-hidden /> : <KeepIcon aria-hidden />}
              </IconButton>
            )}
            {group && actions.editGroup && (
              <IconButton
                label={t("mixer-group-edit", { name })}
                onClick={() => strip.strip.type === "group" && actions.editGroup!(strip.strip.id)}
              >
                <EditIcon aria-hidden />
              </IconButton>
            )}
          </span>
        )}
      </li>
    );
  },
  (a, b) =>
    a.pinned === b.pinned &&
    a.disabled === b.disabled &&
    a.actions === b.actions &&
    JSON.stringify(a.strip) === JSON.stringify(b.strip),
);
