import { useMemo, useState } from "react";
import type { MixerView } from "../shared/bindings/MixerView";
import type { PtzView } from "../shared/bindings/PtzView";
import type { Surface } from "../shared/bindings/Surface";
import type { VmixState } from "../shared/bindings/VmixState";
import { t } from "../shared/i18n";
import { GroupIcon } from "../shared/icons";
import { MixerStrips, type MixerActions } from "../shared/Mixer";
import { OutputSources, OutputSwitches } from "../shared/Outputs";
import { categoryLabel, CHANNELS, COLOR_CATEGORIES, CUSTOM_CATEGORIES, isKnown, onAirOverlays, refId, refLabel } from "../shared/overlays";
import { shownPair } from "../shared/ptz";
import { PtzPair, usePair } from "../shared/PtzCard";
import { hasDesk, type SendReplay } from "../shared/replay";
import { QuickReplay, ReplayDesk, ReplayRecord } from "../shared/ReplayDesk";
import { mixerModel } from "../shared/strips";
import type { ScoreView } from "../shared/bindings/ScoreView";
import type { TickerView } from "../shared/bindings/TickerView";
import type { TitlesView } from "../shared/bindings/TitlesView";
import { ScoreDesk } from "../shared/ScoreDesk";
import { ScoreMatch, ScoreStyles, ScoreTitles } from "../shared/ScoreSetup";
import { TickerDesk } from "../shared/TickerDesk";
import { Segmented, useStored } from "../shared/ui";
import type { TabletBackend } from "./backend";

interface Common {
  backend: TabletBackend;
  surface: Surface;
  vmix: VmixState | null;
  blocked: string | null;
}
type OnError = (title: string, error: unknown) => void;

export function QuickPage({ surface, vmix, blocked, send }: Common & { send: SendReplay }) {
  const replay = vmix?.replay;
  if (!replay) return <p className="empty">{blocked ?? t("replay-none")}</p>;
  const disabled = blocked !== null;
  return (
    <div className="quick-page">
      <ReplayRecord recording={replay.recording} disabled={disabled} send={send} />
      <QuickReplay setup={surface.replay} recording={replay.recording} disabled={disabled} selected={null} onSelect={() => {}} send={send} />
    </div>
  );
}

export function ReplayPage({ surface, vmix, blocked, send }: Common & { send: SendReplay }) {
  const replay = vmix?.replay;
  if (!vmix || !replay) return <p className="empty">{blocked ?? t("replay-none")}</p>;
  if (!hasDesk(vmix)) return <p className="empty">{t("replay-needs-30", { version: vmix.version })}</p>;
  return (
    <div className="desk-page">
      <ReplayRecord recording={replay.recording} disabled={blocked !== null} send={send} />
      <ReplayDesk replay={replay} setup={surface.replay} disabled={blocked !== null} send={send} />
      <button type="button" className="desk-stop" disabled={blocked !== null} onClick={() => send({ cmd: "stop" })}>
        {t("replay-stop")}
      </button>
    </div>
  );
}

export function ControlPage(
  props: Common & { mixer: MixerView; actions: MixerActions; onError: (error: unknown) => void },
) {
  const { backend, surface, vmix, blocked, mixer, actions, onError } = props;
  const [sources, setSources] = useState(false);
  const model = useMemo(() => vmix && mixerModel(vmix, mixer, surface.mixer), [vmix, mixer, surface.mixer]);
  if (!vmix || !model) return <p className="empty">{blocked ?? t("console-offline")}</p>;
  const outputs = { backend, vmix, disabled: blocked !== null, onError };
  return (
    <>
      <OutputSwitches {...outputs} />
      <button type="button" className="options sources" aria-expanded={sources} onClick={() => setSources(!sources)}>
        <GroupIcon className="chevron" aria-hidden />
        {t("output-sources")}
      </button>
      {sources && <OutputSources {...outputs} />}
      <MixerStrips model={model} pins={surface.mixer.pins} disabled={blocked !== null} actions={actions} />
    </>
  );
}

export function OverlayPage(props: Common & { known: ReadonlySet<string> | null; onError: OnError }) {
  const { backend, surface, vmix, blocked, known, onError } = props;
  const shown = onAirOverlays(vmix?.inputs ?? null);
  const { extras } = surface.overlays;
  return (
    <div className="tiles">
      {CHANNELS.map((channel) => {
        const row = surface.overlays.channels.find((overlay) => overlay.channel === channel);
        const live = shown.get(channel);
        const missing = row && !isKnown(row.input, known);
        return (
          <button
            key={channel}
            type="button"
            className="tile"
            data-live={live !== undefined}
            aria-pressed={live !== undefined}
            disabled={blocked !== null || (!live && (!row || missing))}
            aria-label={t(live ? "overlay-off-now" : "overlay-on-now", { channel })}
            onClick={(event) => {
              if (event.detail > 1) return;
              void backend.toggleOverlay(channel).catch((error) => onError(t("overlay-toggle-failed", { channel }), error));
            }}
          >
            <b>{channel}</b>
            <span>{live ? live.title : row ? refLabel(row.input) : t("overlay-unassigned")}</span>
            <small className={missing ? "warn" : undefined}>
              {live ? t("output-external-is-on") : missing ? t("waiting-input") : row ? t("output-is-off") : ""}
            </small>
          </button>
        );
      })}
      {extras.length > 0 && <h2>{t("overlay-extra-title")}</h2>}
      {extras.map(({ id, channel, input }) => {
        const title = refLabel(input);
        const live = shown.get(channel);
        const on = live !== undefined && refId(live) === refId(input);
        const missing = !isKnown(input, known);
        return (
          <button
            key={id}
            type="button"
            className="tile"
            data-live={on}
            aria-pressed={on}
            disabled={blocked !== null || (!on && missing)}
            aria-label={t(on ? "overlay-extra-off" : "overlay-extra-on", { title, channel })}
            onClick={(event) => {
              if (event.detail > 1) return;
              void backend.toggleExtra(id).catch((error) => onError(t("overlay-toggle-failed", { channel }), error));
            }}
          >
            <span>{title}</span>
            <small className={missing ? "warn" : undefined}>
              {t("overlay-extra-number", { number: channel })} · {t(on ? "output-external-is-on" : missing ? "waiting-input" : "output-is-off")}
            </small>
          </button>
        );
      })}
    </div>
  );
}

export function CategoryPage({ backend, surface, blocked, onError }: Common & { onError: OnError }) {
  const labels = surface.categoryLabels;
  return (
    <div className="tiles">
      {[...COLOR_CATEGORIES, ...CUSTOM_CATEGORIES.filter((id) => labels[id])].map((id) => (
        <button
          key={id}
          type="button"
          className="tile"
          disabled={blocked !== null}
          onClick={() => {
            const name = categoryLabel(id, labels);
            void backend.selectCategory(id).catch((error) => onError(t("category-failed", { name }), error));
          }}
        >
          <i className="category" data-category={id} />
          <span>{categoryLabel(id, labels)}</span>
        </button>
      ))}
    </div>
  );
}

export function PtzPage({ backend, view, onError }: { backend: TabletBackend; view: PtzView; onError: OnError }) {
  const { shown, pick } = usePair(view.cameras, shownPair);
  if (view.cameras.length === 0) return <p className="empty">{t("ptz-none-tablet")}</p>;
  return <PtzPair backend={backend} cameras={view.cameras} shown={shown} active={view.active} onPick={pick} onError={onError} />;
}

type Tell = (title: string, body: string) => void;
const SCORE_TABS = ["desk", "match", "titles", "style"] as const;

/** Trang SCORE (T08). Mở lại thì về đúng thẻ đang dùng. */
export function ScorePage({ backend, view, titles, onError }: { backend: TabletBackend; view: ScoreView; titles: TitlesView; onError: Tell }) {
  const [tab, setTab] = useStored<(typeof SCORE_TABS)[number]>("score-tab", "desk");
  return (
    <div className="score-page">
      <Segmented label={t("page-score")} value={tab} options={SCORE_TABS.map((value) => ({ value, label: t(`score-tab-${value}`) }))} onChange={setTab} />
      {tab === "desk" && <ScoreDesk backend={backend} view={view} onError={onError} />}
      {tab === "match" && <ScoreMatch backend={backend} view={view} onError={onError} />}
      {tab === "titles" && <ScoreTitles backend={backend} titles={titles} onError={onError} />}
      {tab === "style" && <ScoreStyles backend={backend} view={view} address={location.origin} />}
    </div>
  );
}

export function TickerPage({ backend, view, titles, onError }: { backend: TabletBackend; view: TickerView; titles: TitlesView; onError: Tell }) {
  return (
    <div className="score-page">
      <TickerDesk backend={backend} view={view} titles={titles} address={location.origin} onError={onError} />
    </div>
  );
}
