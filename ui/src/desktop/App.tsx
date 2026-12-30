import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import type { PlanBackend } from "../shared/backend";
import type { ConnectionView } from "../shared/bindings/ConnectionView";
import type { ControlFileError } from "../shared/bindings/ControlFileError";
import type { ControlView } from "../shared/bindings/ControlView";
import type { Cue } from "../shared/bindings/Cue";
import type { EditError } from "../shared/bindings/EditError";
import type { FileError } from "../shared/bindings/FileError";
import type { ImportReport } from "../shared/bindings/ImportReport";
import type { CueItem } from "../shared/bindings/CueItem";
import type { InputRef } from "../shared/bindings/InputRef";
import type { PlayError } from "../shared/bindings/PlayError";
import type { PlaybackView } from "../shared/bindings/PlaybackView";
import type { ModuleView } from "../shared/bindings/ModuleView";
import type { MixerView } from "../shared/bindings/MixerView";
import type { PlanEdit } from "../shared/bindings/PlanEdit";
import type { PlanView } from "../shared/bindings/PlanView";
import type { Problem } from "../shared/bindings/Problem";
import type { PtzView } from "../shared/bindings/PtzView";
import type { Recovery } from "../shared/bindings/Recovery";
import type { ReplayCommand } from "../shared/bindings/ReplayCommand";
import type { ScanError } from "../shared/bindings/ScanError";
import type { Settings } from "../shared/bindings/Settings";
import type { Theme } from "../shared/bindings/Theme";
import type { Input } from "../shared/bindings/Input";
import type { MixerSetup } from "../shared/bindings/MixerSetup";
import type { ScoreView } from "../shared/bindings/ScoreView";
import type { TickerView } from "../shared/bindings/TickerView";
import type { TitlesView } from "../shared/bindings/TitlesView";
import type { VmixState } from "../shared/bindings/VmixState";
import type { WebView } from "../shared/bindings/WebView";
import { droppedCommand, droppedItem, emptyCue, itemLabel, waitsForInput } from "../shared/commands";
import { actionName } from "../shared/controls";
import { baseName, clock, today } from "../shared/format";
import { t } from "../shared/i18n";
import {
  AddIcon,
  AppendIcon,
  BusyIcon,
  ClearIcon,
  ConnectIcon,
  DarkThemeIcon,
  DisconnectIcon,
  DoneIcon,
  DurationIcon,
  ExportIcon,
  LightThemeIcon,
  ListViewIcon,
  LogIcon,
  MenuOpenIcon,
  MidiIcon,
  MixerIcon,
  MockModeIcon,
  MoreIcon,
  NewPlanIcon,
  OpenIcon,
  PinIcon,
  PreflightIcon,
  PtzIcon,
  HelpIcon,
  QuitIcon,
  RedoIcon,
  ReplayIcon,
  SaveIcon,
  ScoreIcon,
  SettingsIcon,
  ShortcutsIcon,
  ShowInfoIcon,
  StayAwakeIcon,
  TableViewIcon,
  UndoIcon,
  VmixIcon,
  WarningIcon,
} from "../shared/icons";
import { goesEarly, isPlaying, waitsForGo } from "../shared/countdown";
import { Logo } from "../shared/Logo";
import { categoryLabel, refId } from "../shared/overlays";
import { isFunctionKey, vmixKey } from "../shared/vmixKeys";
import { ConnectScreen, LostBanner } from "./Connect";
import { CueEditor } from "./CueEditor";
import { AllowVmixDialog } from "./AllowVmixDialog";
import { CreateDialog, ImportDialog, UnsavedDialog } from "./Dialogs";
import { DevicesDialog, type DeviceTab } from "./DevicesDialog";
import { ExportDialog } from "./ExportDialog";
import { parseInputId } from "./dnd";
import { InfoDialog } from "./InfoDialog";
import { InputPanel, THUMB_SIZES } from "./InputPanel";
import type { Scanning } from "./ListItems";
import { LogDialog } from "./LogDialog";
import { MixerPanel } from "./MixerPanel";
import { MockWithoutPicturesDialog } from "./Mock";
import { NO_REPLAY_SETUP } from "../shared/replay";
import { quickSeconds } from "../shared/ReplayDesk";
import { ReplayPanel } from "./ReplayPanel";
import { ModuleDialog } from "./ModuleDialog";
import { CategoryDialog, CategoryMenu, OverlayPanel } from "./Overlays";
import { PlaybackBar } from "./PlaybackBar";
import { AwakeDialog, ScheduleDialog, StopAndQuitDialog } from "./PlaybackDialogs";
import { PtzPanel } from "./PtzPanel";
import { ScoreDialog } from "./ScoreDialog";
import { SettingsDialog, type SettingsTab } from "./SettingsDialog";
import { StatusBar } from "./StatusBar";
import { Timeline, type CuePatch, type ThumbSize, type TimelineActions } from "./Timeline";
import { LevelContext, LevelStore } from "../shared/levels";
import { useMixerActions } from "../shared/Mixer";
import { TallyContext, TallyStore } from "../shared/tally";
import { useAnyThumb, useListPictures } from "../shared/thumbs";
import { IconButton, Menu, Toasts, useStored, type Toast } from "../shared/ui";
import { RecoveryBanner, Welcome } from "./Welcome";
import { preflight } from "../shared/preflight";
import { PreflightDialog } from "./PreflightDialog";
import { WaitingDialog, waitingCues } from "./WaitingDialog";
import { shareCues } from "./share";

type Dialog =
  | { type: "create" }
  | { type: "info" }
  | { type: "export" }
  | { type: "log" }
  | { type: "settings"; tab?: SettingsTab }
  | { type: "score" }
  | { type: "devices"; tab: DeviceTab | null }
  | { type: "cue"; id: string; item?: string }
  | { type: "import"; file: string; report: ImportReport }
  | { type: "module"; file: string; module: ModuleView }
  | { type: "waiting" }
  | { type: "preflight" }
  | { type: "schedule" }
  | { type: "stopAndQuit" }
  | { type: "awake" }
  | { type: "allowVmix" }
  | { type: "categories" }
  | { type: "mockWithoutPictures" }
  | { type: "unsaved"; then: () => void };

export function App({ backend, initial }: { backend: PlanBackend; initial: Settings }) {
  const [connection, setConnection] = useState<ConnectionView | null>(null);
  const [view, setView] = useState<PlanView | null>(null);
  const [playback, setPlayback] = useState<PlaybackView | null>(null);
  const [awake, setAwake] = useState(false);
  const [vmixKeys, setVmixKeys] = useState(initial.vmixKeys);
  const [recovery, setRecovery] = useState<Recovery | null>(null);
  const [theme, setTheme] = useState(initial.theme);
  const [dialog, setDialog] = useState<Dialog | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [layout, setLayout] = useStored<"table" | "list">("timeline-layout", "table");
  const [thumbSize, setThumbSize] = useStored<ThumbSize>("thumb-size-timeline", "small");
  const anyPicture = useAnyThumb();
  const [panel, setPanel] = useStored<"open" | "closed">("vmix-panel", "open");
  const [mixerPanel, setMixerPanel] = useStored<"open" | "closed">("mixer-panel", "closed");
  const [replayPanel, setReplayPanel] = useStored<"open" | "closed">("replay-panel", "closed");
  const [ptzPanel, setPtzPanel] = useStored<"open" | "closed">("ptz-panel", "closed");
  const [replayCamera, setReplayCamera] = useStored<string>("replay-camera", "1");
  const [panelWidth, setPanelWidth] = useStored<string>("vmix-panel-width", "420");
  const [mixer, setMixer] = useState<MixerView>({ off: [], problem: null });
  const [web, setWeb] = useState<WebView | null>(null);
  const [ptz, setPtz] = useState<PtzView>({ cameras: [], active: null });
  const [controls, setControls] = useState<ControlView | null>(null);
  const [score, setScore] = useState<ScoreView | null>(null);
  const [titles, setTitles] = useState<TitlesView | null>(null);
  const [ticker, setTicker] = useState<TickerView | null>(null);

  const [tallies] = useState(() => new TallyStore());
  const [levels] = useState(() => new LevelStore());

  useEffect(
    () =>
      backend.watchConnection((next) => {
        tallies.update(next);
        setConnection(next);
      }),
    [backend, tallies],
  );
  useEffect(() => backend.watchPlan((next) => setView((old) => shareCues(old, next))), [backend]);
  useEffect(() => backend.watchPlayback(setPlayback), [backend]);
  useEffect(() => backend.watchMixer(setMixer), [backend]);
  useEffect(() => backend.watchWeb(setWeb), [backend]);
  useEffect(() => backend.watchPtz(setPtz), [backend]);
  useEffect(() => backend.watchControls(setControls), [backend]);
  // Chỉ nghe khi màn đang mở, để đồng hồ tỷ số không làm vẽ lại cả cửa sổ lúc không cần.
  const scoring = dialog?.type === "score";
  useEffect(() => {
    if (!scoring) return;
    const stops = [backend.watchScore(setScore), backend.watchTitles(setTitles), backend.watchTicker(setTicker)];
    return () => stops.forEach((stop) => stop());
  }, [backend, scoring]);
  const scoreFailed = useCallback((title: string, body: string) => setToasts((list) => [...list.filter((old) => old.title !== title || old.body !== body).slice(-2), { id: Date.now() + Math.random(), tone: "error", title, body }]), []);
  // Đồng hồ mức của mixer, và mã giờ của bàn replay.
  const needsLevels = mixerPanel === "open" || replayPanel === "open";
  useEffect(() => {
    if (needsLevels) return backend.watchLevels((next) => levels.update(next));
  }, [backend, levels, needsLevels]);
  useEffect(() => void backend.awake().then(setAwake), [backend]);
  useEffect(() => void backend.recovery().then(setRecovery), [backend]);
  useEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);

  const toast = useCallback((entry: Omit<Toast, "id">) => {
    // Chỉ giữ ba thông báo mới nhất, để không che timeline. Cùng một lỗi lặp lại thì chỉ hiện một lần.
    setToasts((list) => [
      ...list.filter((old) => old.title !== entry.title || old.body !== entry.body).slice(-2),
      { ...entry, id: Date.now() + Math.random() },
    ]);
  }, []);
  const fileFailed = useCallback(
    (title: "file-open-failed" | "file-save-failed", path: string, error: unknown) => {
      const { code } = error as FileError;
      toast({ tone: "error", title: t(title, { file: baseName(path) }), body: t(`file-${code ?? "other"}`) });
    },
    [toast],
  );
  const edit = useCallback(
    async (change: PlanEdit): Promise<{ ok: boolean; inserted: string | null }> => {
      try {
        return { ok: true, inserted: await backend.editPlan(change) };
      } catch (error) {
        toast({ tone: "error", title: t("edit-failed"), body: t(`edit-${error as EditError}`) });
        return { ok: false, inserted: null };
      }
    },
    [backend, toast],
  );

  const playing = playback !== null && isPlaying(playback);
  /** Việc làm thay đổi cả kế hoạch thì phải dừng phát trước. */
  const whenIdle = (action: () => void) =>
    playing ? toast({ tone: "error", title: t("edit-failed"), body: t("edit-playing") }) : action();
  const history = (step: Promise<void>) =>
    void step.catch((error) => toast({ tone: "error", title: t("edit-failed"), body: t(`edit-${error as EditError}`) }));
  const start = useCallback(
    (action: Promise<void>) =>
      void action.catch((error) =>
        toast({ tone: "error", title: t("play-failed"), body: t(error === "noCue" satisfies PlayError ? "play-no-cue" : "play-not-connected") }),
      ),
    [toast],
  );

  /** Lệnh bấm tay: không tới được vMix thì phải nói ngay, vì người dùng đang chờ thấy nó chạy. */
  const byHand = useCallback(
    (action: Promise<void>, title: string): Promise<boolean> =>
      action.then(
        () => true,
        (error) => {
          toast({ tone: "error", title, body: problemText(error as Problem) });
          return false;
        },
      ),
    [toast],
  );
  const run = useCallback(
    (item: CueItem) => byHand(backend.runCommand(item), t("command-run-failed", { name: itemLabel(item) })),
    [backend, byHand],
  );
  const mixerFailed = useCallback(
    (error: unknown) => toast({ tone: "error", title: t("mixer-failed"), body: problemText(error as Problem) }),
    [toast],
  );
  const mixerActions = useMixerActions(backend, mixerFailed);
  const outputFailed = useCallback(
    (error: unknown) => toast({ tone: "error", title: t("output-failed"), body: problemText(error as Problem) }),
    [toast],
  );
  const sendReplay = useCallback(
    (command: ReplayCommand) =>
      void backend
        .replay(command)
        .catch((error) => toast({ tone: "error", title: t("replay-failed"), body: problemText(error as Problem) })),
    [backend, toast],
  );
  const deviceFailed = useCallback(
    (title: string, error: unknown) => toast({ tone: "error", title, body: problemText(error as Problem) }),
    [toast],
  );
  // Người bấm nút trên bàn MIDI đang nhìn đây, nên lỗi phải hiện ngay. Lỗi có từ trước khi mở trang thì thôi.
  const controlProblem = controls?.problem ?? null;
  const reported = useRef<number | null>(null);
  useEffect(() => {
    if (!controls) return;
    const count = controlProblem?.count ?? 0;
    const fresh = reported.current !== null && count !== reported.current;
    reported.current = count;
    if (fresh && controlProblem) deviceFailed(t("control-failed", { name: actionName(controlProblem.action) }), controlProblem.problem);
  }, [controls, controlProblem, deviceFailed]);
  const mixerProblem = mixer.problem ? problemText(mixer.problem) : null;
  useEffect(() => {
    if (mixerProblem) toast({ tone: "error", title: t("mixer-failed"), body: mixerProblem });
  }, [mixerProblem, toast]);
  const toggleOverlay = (channel: number) =>
    void byHand(backend.toggleOverlay(channel), t("overlay-toggle-failed", { channel }));
  const showOverlay = (channel: number, input: InputRef | null) =>
    void byHand(backend.showOverlay(channel, input), t("overlay-toggle-failed", { channel }));
  const rewind = () =>
    void backend.rewindVideos().then(
      (count) => toast({ tone: "info", title: t("rewind-done", { count }) }),
      (error) => toast({ tone: "error", title: t("rewind-failed"), body: problemText(error as Problem) }),
    );
  // Giữ nguyên đối tượng khi không có gì đổi, để các mục Video List không vẽ lại theo nhịp phát.
  const scan = playback?.scan ?? null;
  const scanText = JSON.stringify(scan);
  const phaseNow = connection?.phase;
  const sending = playback?.sending;
  const scanning = useMemo<Scanning>(() => {
    const blocked: ScanError | null =
      phaseNow === "mock" ? "mock" : phaseNow !== "connected" ? "offline" : sending === "locked" ? "locked" : playing ? "playing" : null;
    return {
      blocked,
      view: JSON.parse(scanText),
      stop: () => void backend.stopScan(),
      start: (input: Input, from: number, to: number) =>
        void backend.scanList(input.key, from, to).then(
          ({ read, missing }) =>
            toast({
              tone: missing.length > 0 ? "error" : "info",
              title: t("list-scan-done", { count: read }),
              body: missing.length > 0 ? t("list-scan-missing", { numbers: missing.join(", ") }) : undefined,
            }),
          (error: ScanError) => {
            const interrupted = ["stopped", "playing", "onAir"].includes(error);
            toast({
              tone: error === "stopped" ? "info" : "error",
              title: t(interrupted ? "list-scan-interrupted" : "list-scan-failed", { title: input.title }),
              body: t(`scan-${error}`),
            });
          },
        ),
    };
  }, [backend, phaseNow, playing, scanText, sending, toast]);
  const changeTheme = (next: Theme) => {
    setTheme(next);
    void backend.setTheme(next);
  };
  const changeVmixKeys = (on: boolean) => {
    setVmixKeys(on);
    void backend.setVmixKeys(on);
  };
  const toggleAwake = async () => {
    const now = await backend.setAwake(!awake);
    setAwake(now);
    if (now === awake) toast({ tone: "error", title: t("awake-failed"), body: t("awake-failed-body") });
  };

  const plan = view?.plan ?? null;
  const inputs = connection?.vmix?.inputs ?? null;
  useListPictures(inputs);
  // Trạng thái mới nhất cho các hàm cố định bên dưới, để timeline không vẽ lại khi tally đổi.
  const latest = useRef({ view, inputs, selected });
  latest.current = { view, inputs, selected };

  const save = async (as = false): Promise<boolean> => {
    if (!plan || !view) return false;
    const path = !as && view.path ? null : await backend.pickSave(plan.name, "rmplan");
    if (path === null && (as || !view.path)) return false;
    try {
      await backend.savePlan(path);
      return true;
    } catch (error) {
      fileFailed("file-save-failed", path ?? view.path!, error);
      return false;
    }
  };
  /** Hỏi lưu trước khi làm việc sẽ thay kế hoạch đang mở. */
  const guard = (then: () => void) => (view?.dirty ? setDialog({ type: "unsaved", then }) : then());
  const open = async (path: string) => {
    try {
      const report = await backend.openPlan(path);
      setSelected(null);
      setDialog(report && { type: "import", file: baseName(path), report });
    } catch (error) {
      fileFailed("file-open-failed", path, error);
    }
  };
  const pickAndOpen = async () => {
    const path = await backend.pickOpen();
    if (path) await open(path);
  };

  /** Nối kế hoạch con. Chưa mở kế hoạch nào thì mở file đó như bình thường. */
  const pickModule = async () => {
    const path = await backend.pickOpen();
    if (!path) return;
    if (!plan) return open(path);
    const file = baseName(path);
    try {
      const module = await backend.readModule(path);
      if (module.cues > 0) setDialog({ type: "module", file, module });
      else toast({ tone: "error", title: t("module-empty", { file }), body: t("module-empty-body") });
    } catch (error) {
      fileFailed("file-open-failed", path, error);
    }
  };
  const insertModule = async (at: number, cues: number) => {
    const first = await backend.insertModule(at);
    setDialog(null);
    if (!first) return;
    setSelected(first);
    toast({
      tone: "info",
      title: t("module-done", { cues }),
      action: { label: t("plan-undo"), run: () => void backend.undo() },
    });
  };

  const openMock = async () => {
    const path = await backend.pickMock();
    if (!path) return;
    try {
      await backend.loadMock(path);
    } catch (error) {
      fileFailed("file-open-failed", path, error);
    }
  };
  const saveMock = async () => {
    const path = await backend.pickSave(`mock-${connection?.host ?? ""}-${today()}`, "rmmock");
    if (!path) return;
    try {
      const pictures = await backend.saveMock(path);
      const body = pictures > 0 ? t("mock-saved-pictures", { count: pictures }) : t("mock-saved-no-pictures");
      toast({ tone: "info", title: t("mock-saved", { file: baseName(path) }), body });
    } catch (error) {
      fileFailed("file-save-failed", path, error);
    }
  };

  const insertCue = useCallback(
    async (at: number) => {
      const count = latest.current.view?.plan?.cues.length ?? 0;
      const cue = emptyCue(t("cue-default-name", { number: count + 1 }));
      const { inserted } = await edit({ type: "insertCue", at, cue });
      if (inserted) setSelected(inserted);
    },
    [edit],
  );
  const addInput = useCallback(
    /** `id` là khóa của input, hoặc một mục của Video List. */
    async (id: string, target: Cue | null) => {
      const { view, inputs } = latest.current;
      const { key, number } = parseInputId(id);
      const input = inputs?.find((i) => i.key === key);
      const entry = number === null ? null : input?.items[number - 1];
      if (!input || !view?.plan || entry === undefined) return;
      const { dragEffect } = view.plan.info;
      const item = entry === null ? droppedCommand(input, dragEffect) : droppedItem(input, number!, dragEffect);
      if (target) {
        const { ok } = await edit({ type: "addItems", id: target.id, items: [item] });
        if (ok) setSelected(target.id);
      } else {
        const name = (entry?.name || input.title).slice(0, 100) || t("cue-default-name", { number: 1 });
        const cue = { ...emptyCue(name), items: [item] };
        const { inserted } = await edit({ type: "insertCue", at: view.plan.cues.length, cue });
        if (inserted) setSelected(inserted);
      }
    },
    [edit],
  );

  const patches = useRef(Promise.resolve());
  /**
   * Sửa vài ô của một cue. Tab nhanh qua nhiều ô thì bản kế hoạch ở đây còn cũ, nên mỗi lần sửa
   * đợi lần trước xong rồi đọc lại cue từ lõi, để không ghi đè ô vừa sửa.
   */
  const patchCue = useCallback(
    (id: string, change: CuePatch) => {
      patches.current = patches.current.catch(() => {}).then(async () => {
        const cue = (await backend.plan()).plan?.cues.find((c) => c.id === id);
        if (cue) await edit({ type: "updateCue", cue: { ...cue, ...change } });
      });
    },
    [backend, edit],
  );

  const actions = useMemo<TimelineActions>(
    () => ({
      select: setSelected,
      edit: (id) => {
        setSelected(id);
        setDialog({ type: "cue", id });
      },
      move: (id, to) => {
        setSelected(id);
        void edit({ type: "moveCue", id, to });
      },
      setAfter: (cue, after) => void edit({ type: "setAfter", id: cue.id, after }),
      patch: patchCue,
      reject: (problem) => toast({ tone: "error", title: t("edit-failed"), body: t(problem) }),
      playFrom: (id) => {
        setSelected(id);
        start(backend.play(id));
      },
      insert: (at) => void insertCue(at),
      duplicate: async (cue, at) => {
        const name = t("cue-copy-name", { name: cue.name }).slice(0, 100);
        const { inserted } = await edit({ type: "insertCue", at, cue: { ...cue, name } });
        if (inserted) setSelected(inserted);
      },
      remove: async (cue) => {
        const { ok } = await edit({ type: "deleteCue", id: cue.id });
        if (ok) {
          toast({
            tone: "info",
            title: t("cue-deleted", { name: cue.name }),
            action: { label: t("plan-undo"), run: () => void backend.undo() },
          });
        }
      },
      lengthFromCommands: (id) => void edit({ type: "lengthFromCommands", id }),
      dropInput: (key, cue) => void addInput(key, cue),
      run,
      editItem: (id, item) => {
        setSelected(id);
        setDialog({ type: "cue", id, item });
      },
      setItems: (cue, items) => void edit({ type: "updateCue", cue: { ...cue, items } }),
    }),
    [addInput, backend, edit, insertCue, patchCue, run, start, toast],
  );
  const addToSelected = useCallback(
    (key: string) => {
      const { view, selected } = latest.current;
      const cue = view?.plan?.cues.find((c) => c.id === selected);
      if (cue) void addInput(key, cue);
    },
    [addInput],
  );

  // Danh sách khóa chỉ đổi khi vMix thêm bớt input, không đổi theo tally.
  const signature = inputs?.map((i) => `${i.key}\n${i.number}`).join("\n") ?? null;
  const known = useMemo(() => (signature === null ? null : new Set(signature.split("\n"))), [signature]);
  const used = useMemo(() => {
    const refs = new Map<string, InputRef>();
    const add = (ref: InputRef | null) => ref && refs.set(refId(ref), ref);
    for (const overlay of plan?.overlays.channels ?? []) add(overlay.input);
    for (const overlay of plan?.overlays.extras ?? []) add(overlay.input);
    for (const cue of plan?.cues ?? []) {
      for (const overlay of cue.overlays) add(overlay.input);
      for (const item of cue.items) if (item.type === "vmix") add(item.input);
    }
    return [...refs.values()];
  }, [plan]);

  const waiting = useMemo(() => waitingCues(plan?.cues ?? [], plan?.overlays.channels ?? [], known), [plan, known]);

  // Vừa rời Mock Mode: nối được thì báo ngay cue nào trỏ tới input vMix không có (UC-04).
  const leavingMock = useRef(false);
  const phase = connection?.phase;
  useEffect(() => {
    if (phase !== "connected" || !leavingMock.current) return;
    leavingMock.current = false;
    if (waiting.length > 0) setDialog((current) => current ?? { type: "waiting" });
    else if (plan) toast({ tone: "info", title: t("mock-left"), body: t("waiting-none") });
  }, [phase, plan, toast, waiting]);
  // Lần trước tắt app khi đang ở Mock Mode, nhưng file mock không còn đọc được.
  const lostMock = useRef(initial.mock);
  useEffect(() => {
    if (!phase || !lostMock.current) return;
    if (phase === "idle") {
      toast({
        tone: "error",
        title: t("file-open-failed", { file: baseName(lostMock.current) }),
        body: t("mock-lost-body"),
      });
    }
    lostMock.current = null;
  }, [phase, toast]);

  const askQuit = useRef(() => {});
  const awakeNow = useRef(awake);
  awakeNow.current = awake;
  const quit = () => {
    if (awakeNow.current) setDialog({ type: "awake" });
    else if (view?.dirty) setDialog({ type: "unsaved", then: () => void backend.quit() });
    else void backend.quit();
  };
  askQuit.current = () => (playing ? setDialog({ type: "stopAndQuit" }) : quit());
  useEffect(() => backend.onCloseRequested(() => askQuit.current()), [backend]);

  // Hẹn giờ vừa tới nhưng không phát được.
  const alarmNote = playback?.alarmNote ?? null;
  useEffect(() => {
    if (alarmNote) toast({ tone: "error", title: t("alarm-failed"), body: t(`alarm-${alarmNote}`) });
  }, [alarmNote, toast]);

  // Lần tự đặt video về đầu khi bắt đầu phát bị lỗi. Chương trình vẫn chạy tiếp.
  const rewindProblem = playback?.problems.rewind;
  const rewindError = rewindProblem ? problemText(rewindProblem) : null;
  useEffect(() => {
    if (rewindError) toast({ tone: "error", title: t("rewind-failed"), body: rewindError });
  }, [rewindError, toast]);

  const from = plan?.cues.some((cue) => cue.id === selected) ? selected : null;
  const go = () => {
    if (!playback) return;
    const cue = plan?.cues.find((c) => c.id === playback.cue);
    if (playing && !waitsForGo(playback) && !goesEarly(playback, cue?.after)) return;
    start(backend.go(playing ? playback.cue : null, from));
  };
  const play = () => {
    if (playback?.state !== "holding") start(backend.play(playing ? null : from));
  };
  /** Bật hoặc tắt Chờ GO cho cue đang chạy (BR-15). */
  const toggleWait = () => {
    const cue = plan?.cues.find((c) => c.id === playback?.cue);
    if (cue) void edit({ type: "setAfter", id: cue.id, after: cue.after === "continue" ? "waitGo" : "continue" });
  };

  const shortcut = useRef((_: KeyboardEvent) => {});
  shortcut.current = (event) => {
    if (event.altKey || event.isComposing || event.metaKey) return;
    if (isFunctionKey(event)) event.preventDefault();
    const field = (event.target as HTMLElement).closest?.("input, textarea, select, [contenteditable]");
    const channel = event.ctrlKey && event.shiftKey && /^Digit([1-8])$/.exec(event.code)?.[1];
    if (channel) {
      event.preventDefault();
      if (vmixKeys && !field && plan && !event.repeat) toggleOverlay(Number(channel));
      return;
    }
    // Phím tắt vMix nhường ô nhập, hộp thoại và menu đang mở, vì ở đó phím cách và Enter là bấm nút (BR-33).
    const open = document.querySelector("dialog[open], :popover-open");
    if (vmixKeys && connection?.phase === "connected" && replayPanel === "open" && !field && !open) {
      const setup = plan?.replay ?? NO_REPLAY_SETUP;
      const seconds = event.shiftKey || event.ctrlKey ? null : quickSeconds(event.code, setup);
      const stop = event.code === "Escape" && !event.shiftKey && !event.ctrlKey;
      if (seconds !== null || stop) {
        event.preventDefault();
        const camera = Math.min(Number(replayCamera), setup.cameras);
        if (!event.repeat) sendReplay(stop ? { cmd: "stop" } : { cmd: "quick", value: { camera, seconds: seconds! } });
        return;
      }
    }
    if (vmixKeys && connection?.phase === "connected" && inputs && !field && !open) {
      const item = vmixKey(event, inputs);
      if (item !== null) {
        event.preventDefault();
        if (event.repeat) return;
        if (typeof item === "number") toast({ tone: "error", title: t("keys-no-input", { number: item }) });
        else void run(item);
        return;
      }
    }
    if (!event.ctrlKey) {
      // Phím phát chạy cả khi đang mở hộp thoại, vì lúc đó không bấm được nút GO. Chỉ nhường ô nhập.
      if (event.shiftKey || event.repeat || field || !plan) return;
      const pause = playback?.state === "running" || playback?.state === "looping";
      const action = { KeyP: () => (pause ? void backend.pause() : play()), KeyG: go, KeyW: toggleWait }[event.code];
      if (!action) return;
      event.preventDefault();
      return action();
    }
    // Theo phím vật lý, để bộ gõ tiếng Việt không làm sai phím tắt.
    const action = {
      KeyO: () => whenIdle(() => void (event.shiftKey ? pickModule() : guard(() => void pickAndOpen()))),
      KeyS: () => void save(event.shiftKey),
      KeyZ: () => history(event.shiftKey ? backend.redo() : backend.undo()),
      KeyY: () => history(backend.redo()),
    }[event.code];
    if (!action) return;
    const typing = (event.target as HTMLElement).matches?.("input, textarea");
    // Trong ô nhập, Ctrl+Z hoàn tác chữ đang gõ.
    if (typing && (event.code === "KeyZ" || event.code === "KeyY")) return;
    event.preventDefault();
    if (!event.repeat && !document.querySelector("dialog[open]")) action();
  };
  useEffect(() => {
    const listener = (event: KeyboardEvent) => shortcut.current(event);
    window.addEventListener("keydown", listener);
    return () => window.removeEventListener("keydown", listener);
  }, []);

  if (!view || !connection || !playback) return null;

  /** Vì sao lúc này không điều khiển vMix được, `null` là được. */
  const blocked =
    connection.phase === "mock" ? t("sending-mock-help") : connection.phase !== "connected" ? t("console-offline") : sending === "locked" ? t("outcome-locked") : null;
  const panels = [
    { id: "vmix", open: panel === "open", toggle: () => setPanel(panel === "open" ? "closed" : "open"), Icon: VmixIcon },
    { id: "ptz", open: ptzPanel === "open", toggle: () => setPtzPanel(ptzPanel === "open" ? "closed" : "open"), Icon: PtzIcon },
    { id: "replay", open: replayPanel === "open", toggle: () => setReplayPanel(replayPanel === "open" ? "closed" : "open"), Icon: ReplayIcon },
    { id: "mixer", open: mixerPanel === "open", toggle: () => setMixerPanel(mixerPanel === "open" ? "closed" : "open"), Icon: MixerIcon },
  ] as const;
  const openPanels = panels.filter((entry) => entry.open);
  const nextTheme = theme === "dark" ? "light" : "dark";
  const cueIndex = dialog?.type === "cue" ? (plan?.cues.findIndex((c) => c.id === dialog.id) ?? -1) : -1;
  const editedCue = plan?.cues[cueIndex];
  const PhaseIcon = { idle: DisconnectIcon, connecting: BusyIcon, connected: ConnectIcon, retrying: WarningIcon, mock: MockModeIcon }[
    connection.phase
  ];

  const phaseText = t(connection.lostAt ? "phase-lost" : `phase-${connection.phase}`, { host: connection.host });

  return (
    <div className="app">
      <header className="topbar">
        <img className="logo" src="/logo.svg" alt="" />
        <Logo />
        <Menu
          label={t("plan-menu")}
          trigger={
            <>
              {t("plan-menu")}
              <MenuOpenIcon aria-hidden />
            </>
          }
        >
          {playing && <h4>{t("plan-locked")}</h4>}
          <button type="button" disabled={playing} onClick={() => guard(() => setDialog({ type: "create" }))}>
            <NewPlanIcon aria-hidden />
            {t("plan-new")}
          </button>
          <button type="button" disabled={playing} onClick={() => guard(() => void pickAndOpen())}>
            <OpenIcon aria-hidden />
            {t("plan-open")}
            <kbd>Ctrl+O</kbd>
          </button>
          <button type="button" disabled={playing} onClick={() => void pickModule()}>
            <AppendIcon aria-hidden />
            {t("plan-append")}
            <kbd>Ctrl+Shift+O</kbd>
          </button>
          <button type="button" disabled={!plan} onClick={() => void save(true)}>
            <SaveIcon aria-hidden />
            {t("plan-save-as")}
            <kbd>Ctrl+Shift+S</kbd>
          </button>
          <hr />
          <button
            type="button"
            disabled={!plan || playing}
            onClick={() =>
              guard(() => {
                setDialog(null);
                void backend.closePlan();
              })
            }
          >
            <ClearIcon aria-hidden />
            {t("plan-close")}
          </button>
          <button
            type="button"
            onClick={() =>
              void backend.openManual().catch(() => toast({ tone: "error", title: t("manual-failed"), body: t("manual-failed-body") }))
            }
          >
            <HelpIcon aria-hidden />
            {t("manual-open")}
          </button>
          <button type="button" onClick={() => askQuit.current()}>
            <QuitIcon aria-hidden />
            {t("app-quit")}
          </button>
        </Menu>
        {plan && (
          <>
            <button type="button" disabled={!view.dirty} title="Ctrl+S" onClick={() => void save()}>
              <SaveIcon aria-hidden />
              {t("plan-save")}
            </button>
            <IconButton label={`${t("plan-undo")} (Ctrl+Z)`} disabled={!view.canUndo} onClick={() => history(backend.undo())}>
              <UndoIcon aria-hidden />
            </IconButton>
            <IconButton label={`${t("plan-redo")} (Ctrl+Y)`} disabled={!view.canRedo} onClick={() => history(backend.redo())}>
              <RedoIcon aria-hidden />
            </IconButton>
          </>
        )}
        <h1 title={view.path ?? undefined}>
          {plan?.name ?? t("app-name")}
          {view.dirty && <small>{t("plan-unsaved")}</small>}
        </h1>
        <div className="topbar-end">
          {plan && (
            <>
              <button type="button" className="bar-button" title={t("plan-info")} aria-label={t("plan-info")} onClick={() => setDialog({ type: "info" })}>
                <ShowInfoIcon aria-hidden />
                <span>{t("plan-info")}</span>
              </button>
              <button type="button" className="bar-button" title={t("plan-export")} aria-label={t("plan-export")} onClick={() => setDialog({ type: "export" })}>
                <ExportIcon aria-hidden />
                <span>{t("plan-export")}</span>
              </button>
            </>
          )}
          <IconButton label={t("score-open")} onClick={() => setDialog({ type: "score" })}>
            <ScoreIcon aria-hidden />
          </IconButton>
          <IconButton label={t("devices-open")} onClick={() => setDialog({ type: "devices", tab: null })}>
            <MidiIcon aria-hidden />
          </IconButton>
          <IconButton label={t("log-title")} onClick={() => setDialog({ type: "log" })}>
            <LogIcon aria-hidden />
          </IconButton>
          <IconButton label={t("settings-title")} onClick={() => setDialog({ type: "settings" })}>
            <SettingsIcon aria-hidden />
          </IconButton>
          <IconButton label={t(`theme-to-${nextTheme}`)} onClick={() => changeTheme(nextTheme)}>
            {theme === "dark" ? <LightThemeIcon className="swap" aria-hidden /> : <DarkThemeIcon className="swap" aria-hidden />}
          </IconButton>
          <Menu label={t("utilities")} className="icon-button" trigger={<MoreIcon aria-hidden />}>
            <button type="button" disabled={!plan} onClick={() => setDialog({ type: "preflight" })}>
              <PreflightIcon aria-hidden />
              {t("preflight-open")}
            </button>
            <button type="button" aria-pressed={awake} onClick={() => void toggleAwake()}>
              <StayAwakeIcon aria-hidden />
              {t("awake")}
              {awake && <DoneIcon className="done" aria-hidden />}
            </button>
            <button type="button" onClick={() => setDialog({ type: "settings", tab: "keys" })}>
              <ShortcutsIcon aria-hidden />
              {t("keys-open")}
            </button>
          </Menu>
          <span className="chip" data-phase={connection.phase} role="status" title={phaseText}>
            <PhaseIcon aria-hidden />
            <span>{phaseText}</span>
          </span>
          {connection.vmix && !connection.mock && (
            <Menu label={t("vmix-menu")} className="icon-button chip-menu" trigger={<MenuOpenIcon aria-hidden />}>
              <h4>{t("status-vmix", { version: connection.vmix.version, edition: connection.vmix.edition })}</h4>
              {sending === "locked" && (
                <button type="button" disabled={playing} title={playing ? t("allow-error-playing") : undefined} onClick={() => setDialog({ type: "allowVmix" })}>
                  <PinIcon aria-hidden />
                  {t("allow-open")}
                </button>
              )}
              {connection.allowed && (
                <button type="button" title={t("lock-help")} onClick={() => void backend.lockVmix()}>
                  <PinIcon aria-hidden />
                  {t("lock-vmix")}
                </button>
              )}
              <button type="button" disabled={playing} onClick={() => void backend.disconnect()}>
                <DisconnectIcon aria-hidden />
                {t("connect-disconnect")}
              </button>
            </Menu>
          )}
          <Clock />
        </div>
      </header>

      {plan && (
        <PlaybackBar
          backend={backend}
          plan={plan}
          view={playback}
          selected={selected}
          ready={connection.phase !== "idle" && connection.phase !== "connecting"}
          onPlay={play}
          onGo={go}
          onWait={toggleWait}
          onSchedule={() => setDialog({ type: "schedule" })}
          onAllow={() => setDialog({ type: "allowVmix" })}
        >
          <CategoryMenu
            labels={plan.categoryLabels}
            onSelect={(id) =>
              void byHand(
                backend.selectCategory(id),
                t("category-failed", { name: categoryLabel(id, plan.categoryLabels) }),
              )
            }
            onEdit={() => setDialog({ type: "categories" })}
          />
          <OverlayPanel
            overlays={plan.overlays}
            playback={playback}
            inputs={inputs}
            used={used}
            known={known}
            onChange={(overlays) => void edit({ type: "setOverlays", overlays })}
            onToggle={toggleOverlay}
            onShow={showOverlay}
          />
        </PlaybackBar>
      )}

      <div className="workspace">
        <main className="main">
          {recovery && (
            <RecoveryBanner
              recovery={recovery}
              onRestore={() =>
                guard(() => {
                  setDialog(null);
                  setRecovery(null);
                  void backend.restoreRecovery();
                })
              }
              onDiscard={() => {
                setRecovery(null);
                void backend.discardRecovery();
              }}
            />
          )}
          {plan ? (
            <>
              <div className="toolbar">
                <button
                  type="button"
                  className="primary"
                  disabled={playing}
                  title={playing ? t("cue-order-locked") : undefined}
                  onClick={() => void insertCue(plan.cues.length)}
                >
                  <AddIcon aria-hidden />
                  {t("timeline-add")}
                </button>
                <button
                  type="button"
                  title={t("timeline-length-help")}
                  disabled={plan.cues.length === 0}
                  onClick={() => void edit({ type: "lengthFromCommands", id: null })}
                >
                  <DurationIcon aria-hidden />
                  {t("timeline-length")}
                </button>
                {waiting.length > 0 && (
                  <button type="button" className="warn" onClick={() => setDialog({ type: "waiting" })}>
                    <WarningIcon aria-hidden />
                    {t("waiting-count", { count: waiting.length })}
                  </button>
                )}
                {anyPicture && layout === "table" && (
                  <div className="segmented" role="group" aria-label={t("thumbs-size")}>
                    {THUMB_SIZES.map((value) => {
                      const label = t(`thumbs-size-${value}`);
                      return (
                        <button
                          key={value}
                          type="button"
                          title={`${t("thumbs-size")}: ${label}`}
                          aria-label={label}
                          aria-pressed={thumbSize === value}
                          onClick={() => setThumbSize(value)}
                        >
                          {value[0]!.toUpperCase()}
                        </button>
                      );
                    })}
                  </div>
                )}
                <div className="segmented">
                  <button type="button" aria-pressed={layout === "table"} onClick={() => setLayout("table")}>
                    <TableViewIcon aria-hidden />
                    {t("timeline-view-table")}
                  </button>
                  <button type="button" aria-pressed={layout === "list"} onClick={() => setLayout("list")}>
                    <ListViewIcon aria-hidden />
                    {t("timeline-view-list")}
                  </button>
                </div>
              </div>
              <TallyContext value={tallies}>
                <Timeline
                  view={view}
                  layout={layout}
                  thumbs={thumbSize}
                  selected={selected}
                  known={known}
                  playback={playback}
                  actions={actions}
                />
              </TallyContext>
            </>
          ) : (
            <Welcome
              backend={backend}
              onCreate={() => setDialog({ type: "create" })}
              onPick={() => void pickAndOpen()}
              onOpen={(path) => void open(path)}
            />
          )}
        </main>
        {openPanels.length > 0 && (
          <Splitter
            width={Number(panelWidth)}
            columns={openPanels.length}
            onChange={(width) => setPanelWidth(String(width))}
          />
        )}
        {openPanels.length > 0 && (
          <div className="sides" data-count={openPanels.length} style={{ "--side-width": `${panelWidth}px` } as CSSProperties}>
            {panel === "open" && (
            <aside className="side" aria-label={t("panel-vmix")}>
              {connection.vmix ? (
                <>
                  {connection.phase === "retrying" && <LostBanner view={connection} backend={backend} />}
                  <InputPanel
                    backend={backend}
                    vmix={connection.vmix}
                    host={connection.host}
                    mock={connection.mock}
                    stale={connection.phase === "retrying"}
                    onSaveMock={(pictures) =>
                      pictures > 0 ? void saveMock() : setDialog({ type: "mockWithoutPictures" })
                    }
                    onOpenMock={() => void openMock()}
                    onGoLive={() => {
                      leavingMock.current = true;
                      void backend.goLive();
                    }}
                    onRun={run}
                    onRewind={rewind}
                    scanning={scanning}
                    onAdd={plan ? addToSelected : null}
                    canAdd={plan?.cues.some((cue) => cue.id === selected) ?? false}
                  />
                </>
              ) : (
                <ConnectScreen view={connection} backend={backend} quiet={!plan} onOpenMock={() => void openMock()} />
              )}
            </aside>
            )}
            {ptzPanel === "open" && (
              <aside className="side" aria-label={t("panel-ptz")}>
                <PtzPanel backend={backend} view={ptz} onSetup={() => setDialog({ type: "devices", tab: "camera" })} onError={deviceFailed} />
              </aside>
            )}
            {replayPanel === "open" && (
              <aside className="side" aria-label={t("panel-replay")}>
                <LevelContext value={levels}>
                  <ReplayPanel
                    vmix={connection.vmix ?? NO_VMIX}
                    setup={plan?.replay ?? NO_REPLAY_SETUP}
                    blocked={blocked}
                    selected={Number(replayCamera)}
                    onSelect={(camera) => setReplayCamera(String(camera))}
                    send={sendReplay}
                    onChange={plan && ((replay) => void edit({ type: "setReplay", replay }))}
                  />
                </LevelContext>
              </aside>
            )}
            {mixerPanel === "open" && (
              <aside className="side" aria-label={t("panel-mixer")}>
                <LevelContext value={levels}>
                  <MixerPanel
                    backend={backend}
                    onOutputError={outputFailed}
                    vmix={connection.vmix ?? NO_VMIX}
                    view={mixer}
                    setup={plan?.mixer ?? NO_MIXER}
                    blocked={blocked}
                    actions={mixerActions}
                    onChange={plan && ((mixer) => void edit({ type: "setMixer", mixer }))}
                  />
                </LevelContext>
              </aside>
            )}
          </div>
        )}
        <div className="panel-toggles" role="group" aria-label={t("panel-toggles")}>
          {panels.map(({ id, open, toggle, Icon }) => (
            <button key={id} type="button" className="panel-toggle" aria-label={t(`panel-${id}`)} title={t(`panel-${id}-toggle`)} aria-pressed={open} onClick={toggle}>
              <Icon aria-hidden />
              <span>{t(`panel-${id}`)}</span>
            </button>
          ))}
        </div>
      </div>

      <StatusBar
        plan={plan && { total: view.total, cues: plan.cues.length }}
        vmix={connection.vmix}
        live={connection.liveTally}
        stale={connection.phase !== "connected"}
        web={web}
        awake={awake}
        keysOff={!vmixKeys}
        real={sending === "on" && connection.vmix?.simulated === false}
      />
      <Toasts list={toasts} onClose={(id) => setToasts((list) => list.filter((entry) => entry.id !== id))} />

      {dialog?.type === "create" && (
        <CreateDialog
          onClose={() => setDialog(null)}
          onCreate={async (name) => {
            try {
              await backend.createPlan(name, today());
              setSelected(null);
              setDialog(null);
            } catch (error) {
              toast({ tone: "error", title: t("edit-failed"), body: t(`edit-${error as EditError}`) });
            }
          }}
        />
      )}
      {dialog?.type === "info" && plan && (
        <InfoDialog
          plan={plan}
          onClose={() => setDialog(null)}
          onSave={async (name, info) => (await edit({ type: "setInfo", name, info })).ok}
        />
      )}
      {dialog?.type === "export" && plan && (
        <ExportDialog
          plan={plan}
          backend={backend}
          web={web}
          onClose={() => setDialog(null)}
          onError={(path, error) => fileFailed("file-save-failed", path, error)}
          onDone={(path) => {
            setDialog(null);
            toast({
              tone: "info",
              title: t("export-done", { file: baseName(path) }),
              action: { label: t("export-open"), run: () => void backend.openExported() },
            });
          }}
        />
      )}
      {dialog?.type === "score" && score && titles && ticker && (
        <ScoreDialog backend={backend} score={score} titles={titles} ticker={ticker} web={web} onError={scoreFailed} onClose={() => setDialog(null)} />
      )}
      {dialog?.type === "log" && <LogDialog backend={backend} onClose={() => setDialog(null)} />}
      {dialog?.type === "settings" && (
        <SettingsDialog
          tab={dialog.tab}
          backend={backend}
          connection={connection}
          locked={sending === "locked"}
          playing={playing}
          theme={theme}
          onTheme={changeTheme}
          vmixKeys={vmixKeys}
          onVmixKeys={changeVmixKeys}
          onOpenInfo={plan && (() => setDialog({ type: "info" }))}
          onOpenLog={() => setDialog({ type: "log" })}
          onAllow={() => setDialog({ type: "allowVmix" })}
          onClose={() => setDialog(null)}
        />
      )}
      {dialog?.type === "devices" && controls && (
        <DevicesDialog
          backend={backend}
          tab={dialog.tab}
          view={controls}
          ptz={ptz}
          inputs={inputs}
          onClose={() => setDialog(null)}
          onDone={(title) => toast({ tone: "info", title })}
          onFileError={(kind, path, error) => {
            if (typeof error !== "string") return fileFailed(`file-${kind}-failed`, path, error);
            toast({ tone: "error", title: t("file-open-failed", { file: baseName(path) }), body: t(`assign-file-${error as ControlFileError}`) });
          }}
        />
      )}
      {dialog?.type === "cue" && plan && editedCue && (
        <CueEditor
          key={dialog.id}
          cue={editedCue}
          item={dialog.item ?? null}
          onTry={async (item) => {
            // Bản nháp không gắn vào nút nào trong kế hoạch.
            const draft = { ...item, id: "" };
            if (waitsForInput(draft, known)) return t("outcome-missingInput");
            return backend.runCommand(draft).then(
              () => null,
              (error) => problemText(error as Problem),
            );
          }}
          position={cueIndex + 1}
          info={plan.info}
          overlays={plan.overlays}
          inputs={inputs}
          used={used}
          onClose={() => setDialog(null)}
          onSave={async (cue) => (await edit({ type: "updateCue", cue })).ok}
        />
      )}
      {dialog?.type === "import" && (
        <ImportDialog file={dialog.file} report={dialog.report} onClose={() => setDialog(null)} />
      )}
      {dialog?.type === "module" && plan && (
        <ModuleDialog
          file={dialog.file}
          module={dialog.module}
          plan={plan}
          selected={selected}
          onClose={() => setDialog(null)}
          onInsert={(at) => void insertModule(at, dialog.module.cues)}
        />
      )}
      {dialog?.type === "waiting" && (
        <WaitingDialog
          waiting={waiting}
          onRescan={connection.mock ? null : () => void backend.retry()}
          onSelect={(id) => {
            setDialog(null);
            setSelected(id);
          }}
          onClose={() => setDialog(null)}
        />
      )}
      {dialog?.type === "preflight" && plan && (
        <PreflightDialog
          checks={preflight({ connection, sending: playback.sending, plan, known, awake })}
          fixes={{
            vmix: connection.mock ? undefined : { label: t("preflight-fix-connect"), run: () => setDialog({ type: "settings", tab: "vmix" }) },
            mock: playing
              ? undefined
              : {
                  label: t("preflight-fix-live"),
                  run: () => {
                    leavingMock.current = true;
                    void backend.goLive();
                  },
                },
            sending: playing ? undefined : { label: t("preflight-fix-allow"), run: () => setDialog({ type: "allowVmix" }) },
            inputs: { label: t("preflight-fix-inputs"), run: () => setDialog({ type: "waiting" }) },
            awake: { label: t("preflight-fix-awake"), run: () => void toggleAwake() },
          }}
          onSelect={(id) => setDialog({ type: "cue", id })}
          onClose={() => setDialog(null)}
        />
      )}
      {dialog?.type === "schedule" && plan && (
        <ScheduleDialog
          current={playback.schedule}
          start={plan.info.start}
          onClose={() => setDialog(null)}
          onSave={(schedule) => {
            setDialog(null);
            void backend.setSchedule(schedule);
          }}
        />
      )}
      {dialog?.type === "stopAndQuit" && (
        <StopAndQuitDialog
          onClose={() => setDialog(null)}
          onStop={() => void backend.stop().then(quit)}
        />
      )}
      {dialog?.type === "awake" && (
        <AwakeDialog
          onClose={() => setDialog(null)}
          onQuit={async () => {
            setDialog(null);
            const still = await backend.setAwake(false);
            setAwake(still);
            awakeNow.current = still;
            quit();
          }}
        />
      )}
      {dialog?.type === "allowVmix" && connection.vmix && (
        <AllowVmixDialog backend={backend} connection={connection} onClose={() => setDialog(null)} />
      )}
      {dialog?.type === "categories" && plan && (
        <CategoryDialog
          labels={plan.categoryLabels}
          onClose={() => setDialog(null)}
          onSave={async (labels) => {
            if ((await edit({ type: "setCategoryLabels", labels })).ok) setDialog(null);
          }}
        />
      )}
      {dialog?.type === "mockWithoutPictures" && (
        <MockWithoutPicturesDialog
          onClose={() => setDialog(null)}
          onSave={() => {
            setDialog(null);
            void saveMock();
          }}
        />
      )}
      {dialog?.type === "unsaved" && (
        <UnsavedDialog
          name={plan?.name ?? ""}
          onClose={() => setDialog(null)}
          onDiscard={() => {
            setDialog(null);
            dialog.then();
          }}
          onSave={async () => {
            if (!(await save())) return;
            setDialog(null);
            dialog.then();
          }}
        />
      )}
    </div>
  );
}

/** Chưa nối vMix và chưa mở kế hoạch. */
const NO_VMIX = { version: "", inputs: [], buses: [], outputs: [], streams: [], replay: null } as unknown as VmixState;
const NO_MIXER: MixerSetup = { groups: [], pins: [], fadeMs: 300 };

const problemText = ({ outcome, detail }: Problem) => [t(`outcome-${outcome}`), detail].filter(Boolean).join(" ");

const PANEL_MIN = 320;
const PANEL_MAX = 900;

function Splitter(props: { width: number; columns: number; onChange: (width: number) => void }) {
  const { width, onChange } = props;
  // Cùng mốc với `sides.css`: cửa sổ rộng thì các bảng đứng cạnh nhau.
  const columns = () => (window.innerWidth >= 1700 ? props.columns : 1);
  const clamp = (value: number) => Math.round(Math.min(PANEL_MAX, Math.max(PANEL_MIN, value)));
  return (
    <div
      className="splitter"
      role="separator"
      aria-orientation="vertical"
      aria-label={t("panel-vmix")}
      aria-valuenow={width}
      aria-valuemin={PANEL_MIN}
      aria-valuemax={PANEL_MAX}
      tabIndex={0}
      onPointerDown={(event) => event.currentTarget.setPointerCapture(event.pointerId)}
      onPointerMove={(event) => {
        // Mép phải của cột bảng là thanh bảng dọc, hoặc mép cửa sổ khi thanh đó nằm ngang.
        const right = event.currentTarget.nextElementSibling!.getBoundingClientRect().right;
        if (event.currentTarget.hasPointerCapture(event.pointerId)) onChange(clamp((right - event.clientX) / columns()));
      }}
      onKeyDown={(event) => {
        const step = { ArrowLeft: 20, ArrowRight: -20 }[event.key];
        if (step) onChange(clamp(width + step));
      }}
    />
  );
}

function Clock() {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 200);
    return () => clearInterval(timer);
  }, []);
  return <time className="clock">{clock(now)}</time>;
}
