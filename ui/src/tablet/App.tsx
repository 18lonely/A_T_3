import { useCallback, useEffect, useMemo, useState } from "react";
import type { PlayError } from "../shared/bindings/PlayError";
import type { Problem } from "../shared/bindings/Problem";
import type { ReplayCommand } from "../shared/bindings/ReplayCommand";
import { t } from "../shared/i18n";
import {
  CategoryIcon,
  CueIcon,
  DarkThemeIcon,
  DisconnectIcon,
  LightThemeIcon,
  MixerIcon,
  OverlayIcon,
  PtzIcon,
  QuickReplayIcon,
  ReplayIcon,
  ScoreIcon,
  TickerIcon,
  WarningIcon,
} from "../shared/icons";
import { LevelContext, LevelStore } from "../shared/levels";
import { useMixerActions } from "../shared/Mixer";
import { TallyContext, TallyStore } from "../shared/tally";
import { useListPictures } from "../shared/thumbs";
import { IconButton, Toasts, useStored, type Toast } from "../shared/ui";
import type { Snapshot, TabletBackend } from "./backend";
import { CuePage } from "./CuePage";
import { CategoryPage, ControlPage, OverlayPage, PtzPage, QuickPage, ReplayPage, ScorePage, TickerPage } from "./pages";
import { SignIn } from "./SignIn";
import { Transport } from "./Transport";

const PAGES = [
  { id: "cue", Icon: CueIcon },
  { id: "quick", Icon: QuickReplayIcon },
  { id: "replay", Icon: ReplayIcon },
  { id: "ctrl", Icon: MixerIcon },
  { id: "ovl", Icon: OverlayIcon },
  { id: "cat", Icon: CategoryIcon },
  { id: "ptz", Icon: PtzIcon },
  { id: "score", Icon: ScoreIcon },
  { id: "ticker", Icon: TickerIcon },
] as const;
type Page = (typeof PAGES)[number]["id"];

export function App({ backend }: { backend: TabletBackend }) {
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  const [page, setPage] = useStored<Page>("page", "cue");
  const [theme, setTheme] = useStored<"dark" | "light">("theme", "dark");
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [tallies] = useState(() => new TallyStore());
  const [levels] = useState(() => new LevelStore());

  useEffect(() => backend.watch(setSnapshot), [backend]);
  useEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);
  const { link = "connecting", surface = null, playback = null, connection = null } = snapshot ?? {};
  useEffect(() => {
    if (connection) tallies.update(link === "live" ? connection : { ...connection, phase: "retrying" });
  }, [connection, link, tallies]);
  useListPictures(connection?.vmix?.inputs ?? null);
  const needsLevels = link === "live" && (page === "ctrl" || page === "replay");
  useEffect(() => {
    if (needsLevels) return backend.watchLevels((next) => levels.update(next));
  }, [backend, levels, needsLevels]);

  const tell = useCallback((title: string, body: string) => {
    setToasts((list) => [
      ...list.filter((old) => old.title !== title || old.body !== body).slice(-1),
      { id: Date.now() + Math.random(), tone: "error", title, body },
    ]);
  }, []);
  const fail = useCallback((title: string, error: unknown) => {
    tell(title, errorText(error));
  }, [tell]);
  const mixerFailed = useCallback((error: unknown) => fail(t("mixer-failed"), error), [fail]);
  const mixerActions = useMixerActions(backend, mixerFailed);
  const sendReplay = useCallback(
    (command: ReplayCommand) => void backend.replay(command).catch((error) => fail(t("replay-failed"), error)),
    [backend, fail],
  );
  const mixerProblem = snapshot?.mixer.problem;
  const mixerText = mixerProblem ? errorText(mixerProblem) : null;
  useEffect(() => {
    if (mixerProblem) fail(t("mixer-failed"), mixerProblem);
    // Cùng một lỗi thì chỉ báo một lần.
  }, [mixerText, fail]);

  const vmix = connection?.vmix ?? null;
  const known = useKnown(vmix?.inputs ?? null);
  if (!snapshot || link === "connecting" || (link !== "signedOut" && (!surface || !playback || !connection))) {
    return <main className="waiting">{t("tablet-connecting")}</main>;
  }
  if (link === "signedOut" || !surface || !playback || !connection) return <SignIn backend={backend} />;

  /** Vì sao chưa điều khiển vMix được. Mất kết nối tới app thì cả trang bị khóa, xem dưới. */
  const blocked =
    playback.sending === "on" ? null : t(playback.sending === "offline" ? "console-offline" : `outcome-${playback.sending}`);
  const common = { backend, vmix, blocked, surface };
  const nextTheme = theme === "dark" ? "light" : "dark";
  return (
    <div className="tablet" data-link={link}>
      {/* Mất kết nối thì cả trang chuyển xám và không nhận chạm (UC-18). */}
      <div className="tablet-body" inert={link !== "live"}>
        <Transport surface={surface} playback={playback} backend={backend} onError={fail} />
        {blocked && (
          <p className="blocked warn" role="status">
            <WarningIcon aria-hidden />
            {blocked}
          </p>
        )}
        <TallyContext value={tallies}>
          <LevelContext value={levels}>
            <main className="page" data-page={page}>
              {page === "cue" && <CuePage {...common} playback={playback} known={known} onError={fail} />}
              {page === "quick" && <QuickPage {...common} send={sendReplay} />}
              {page === "replay" && <ReplayPage {...common} send={sendReplay} />}
              {page === "ctrl" && (
                <ControlPage {...common} mixer={snapshot.mixer} actions={mixerActions} onError={(error) => fail(t("output-failed"), error)} />
              )}
              {page === "ovl" && <OverlayPage {...common} known={known} onError={fail} />}
              {page === "cat" && <CategoryPage {...common} onError={fail} />}
              {page === "score" && snapshot.score && <ScorePage backend={backend} view={snapshot.score} titles={snapshot.titles} onError={tell} />}
              {page === "ticker" && snapshot.ticker && <TickerPage backend={backend} view={snapshot.ticker} titles={snapshot.titles} onError={tell} />}
              {/* Mất kết nối thì gỡ trang ra, để tay đang giữ được coi là đã thả. */}
              {page === "ptz" && link === "live" && <PtzPage backend={backend} view={snapshot.ptz} onError={fail} />}
            </main>
          </LevelContext>
        </TallyContext>
        <nav className="pages">
          {PAGES.map(({ id, Icon }) => (
            <button key={id} type="button" aria-label={t(`page-${id}`)} aria-current={page === id ? "page" : undefined} onClick={() => setPage(id)}>
              <Icon aria-hidden />
              <span>{t(`page-${id}`)}</span>
              {/* Điện thoại hẹp không đủ chỗ cho tên đầy đủ ở cỡ chữ đọc được. */}
              {id === "quick" && <span className="page-short">{t("page-quick-short")}</span>}
            </button>
          ))}
          <IconButton label={t(`theme-to-${nextTheme}`)} onClick={() => setTheme(nextTheme)}>
            {theme === "dark" ? <LightThemeIcon className="swap" aria-hidden /> : <DarkThemeIcon className="swap" aria-hidden />}
          </IconButton>
        </nav>
      </div>
      {link !== "live" && (
        <div className="lost" role="alert">
          <DisconnectIcon aria-hidden />
          <strong>{t("tablet-lost")}</strong>
          <p>{t("tablet-lost-help")}</p>
        </div>
      )}
      <Toasts list={toasts} onClose={(id) => setToasts((list) => list.filter((toast) => toast.id !== id))} />
    </div>
  );
}

/** Danh sách khóa chỉ đổi khi vMix thêm bớt input, để các nút không vẽ lại theo tally. */
function useKnown(inputs: { key: string; number: number }[] | null) {
  const signature = inputs?.map((input) => `${input.key}\n${input.number}`).join("\n") ?? null;
  return useMemo(() => (signature === null ? null : new Set(signature.split("\n"))), [signature]);
}

export function errorText(error: unknown): string {
  if (typeof error === "string") {
    if (error === ("noCue" satisfies PlayError)) return t("play-no-cue");
    if (error === ("notConnected" satisfies PlayError)) return t("tablet-not-connected");
    return t("tablet-refused");
  }
  const { outcome, detail } = error as Problem;
  return [t(`outcome-${outcome}`), detail].filter(Boolean).join(" ");
}
