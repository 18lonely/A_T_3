import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { PlanBackend } from "../shared/backend";
import type { Levels } from "../shared/bindings/Levels";

/** Đăng ký nghe trước rồi mới đọc trạng thái, để không lọt thay đổi ở giữa. */
function watch<T>(name: string, onView: (view: T) => void): () => void {
  let active = true;
  const stop = listen<T>(name, (event) => active && onView(event.payload));
  void stop.then(() => invoke<T>(name)).then((view) => active && onView(view));
  return () => {
    active = false;
    void stop.then((unlisten) => unlisten());
  };
}

export const tauriBackend: PlanBackend = {
  settings: () => invoke("settings"),
  setTheme: (theme) => invoke("set_theme", { theme }),
  watchConnection: (onView) => watch("connection", onView),
  connect: (host, port) => invoke("connect", { host, port }),
  disconnect: () => invoke("disconnect"),
  allowVmix: (vmix) => invoke("allow_vmix", { vmix }),
  lockVmix: () => invoke("lock_vmix"),
  retry: () => invoke("retry"),
  watchThumbs: (onView) => watch("thumbs", onView),
  thumbUrl: (key, revision) => `http://thumb.localhost/${key}?${revision}`,
  refreshThumbs: (key) => invoke("refresh_thumbs", { key }),

  watchPlayback: (onView) => watch("playback", onView),
  play: (from) => invoke("play", { from }),
  pause: () => invoke("pause"),
  stop: () => invoke("stop"),
  go: (held, from) => invoke("go", { held, from }),
  setRepeat: (on) => invoke("set_repeat", { on }),
  setSchedule: (schedule) => invoke("set_schedule", { schedule }),

  runCommand: (item) => invoke("run_command", { item }),
  rewindVideos: () => invoke("rewind_videos"),
  scanList: (key, from, to) => invoke("scan_list", { key, from, to }),
  stopScan: () => invoke("stop_scan"),
  toggleOverlay: (channel) => invoke("toggle_overlay", { channel }),
  showOverlay: (channel, input) => invoke("show_overlay", { channel, input }),
  selectCategory: (name) => invoke("select_category", { name }),

  watchMixer: (onView) => watch("mixer", onView),
  setLevel: (strip, level) => invoke("set_level", { strip, level }),
  setAudible: (strip, on) => invoke("set_audible", { strip, on }),
  setSwitch: (to, on) => invoke("set_switch", { to, on }),
  setOutput: (output, source) => invoke("set_output", { output, source }),
  replay: (command) => invoke("replay", { command }),
  watchLevels(onLevels) {
    const stop = listen<Levels>("levels", (event) => onLevels(event.payload));
    void invoke("watch_levels", { on: true });
    return () => {
      void invoke("watch_levels", { on: false });
      void stop.then((unlisten) => unlisten());
    };
  },

  watchScore: (onView) => watch("score", onView),
  watchTitles: (onView) => watch("titles", onView),
  watchTicker: (onView) => watch("ticker", onView),
  sports: () => invoke("sports"),
  scoreOrder: (order) => invoke("score_order", { order }),
  scoreEdit: (edit) => invoke("score_edit", { edit }),
  titleEdit: (edit) => invoke("title_edit", { edit }),
  resendTitles: () => invoke("resend_titles"),
  tickerOrder: (order) => invoke("ticker_order", { order }),
  setTickerTitle: (title) => invoke("set_ticker_title", { title }),
  logoUrl: (side, logo) => `http://thumb.localhost/score-logo-${side}?${logo}`,
  async pickLogo(side) {
    const path = await invoke<string | null>("pick_logo");
    return path === null ? null : invoke<boolean>("set_logo", { side, path });
  },
  companionPreview: (options, page) => invoke("companion_preview", { options, page }),
  exportCompanion: (path, options, base, pin) => invoke("export_companion", { path, options, base, pin }),

  watchPtz: (onView) => watch("ptz", onView),
  ptzHold: (camera, order) => invoke("ptz_hold", { camera, order }),
  ptzCommand: (camera, command) => invoke("ptz_command", { camera, command }),
  ptzSetup: () => invoke("ptz_setup"),
  setPtzSetup: (setup) => invoke("set_ptz_setup", { setup }),
  watchTally: (onView) => watch("tally", onView),
  setTally: (setup) => invoke("set_tally", { setup }),
  testTally: (id, on) => invoke("test_tally", { id, on }),
  watchControls: (onView) => watch("controls", onView),
  actions: () => invoke("actions"),
  setControls: (setup) => invoke("set_controls", { setup }),
  learnControl: (on) => invoke("learn_control", { on }),
  virtualSignal: (signal) => invoke("virtual_signal", { signal }),
  pickControls: () => invoke("pick_controls"),
  exportControls: (path) => invoke("export_controls", { path }),
  importControls: (path) => invoke("import_controls", { path }),

  catalog: () => invoke("catalog"),
  watchPlan: (onView) => watch("plan", onView),
  onCloseRequested(ask) {
    const stop = listen("close-requested", ask);
    return () => void stop.then((unlisten) => unlisten());
  },
  quit: () => invoke("quit"),
  watchBackground: (onView) => watch("background", onView),
  openMain: () => invoke("open_main"),
  awake: () => invoke("awake"),
  setAwake: (on) => invoke("set_awake", { on }),
  setVmixKeys: (on) => invoke("set_vmix_keys", { on }),
  version: () => invoke("version"),
  setThumbs: (thumbs) => invoke("set_thumbs", { thumbs }),
  setPlanDefaults: (defaults) => invoke("set_plan_defaults", { defaults }),
  checkVmix: (host, port) => invoke("check_vmix", { host, port }),
  watchWeb: (onView) => watch("web", onView),
  setWeb: (settings) => invoke("set_web", { settings }),
  setWebPin: (pin) => invoke("set_web_pin", { pin }),

  logDays: () => invoke("log_days"),
  logCommands: (day, after) => invoke("log_commands", { day, after }),
  logAir: (day) => invoke("log_air", { day }),
  exportLog: (day, air, path) => invoke("export_log", { day, air, path }),
  exportTrial: (path) => invoke("export_trial", { path }),
  openLogFolder: () => invoke("open_log_folder"),
  openManual: () => invoke("open_manual"),

  createPlan: (name, date) => invoke("create_plan", { name, date }),
  openPlan: (path) => invoke("open_plan", { path }),
  savePlan: (path) => invoke("save_plan", { path }),
  closePlan: () => invoke("close_plan"),
  readModule: (path) => invoke("read_module", { path }),
  insertModule: (at) => invoke("insert_module", { at }),
  plan: () => invoke("plan"),
  editPlan: (edit) => invoke("edit_plan", { edit }),
  undo: () => invoke("undo"),
  redo: () => invoke("redo"),

  recovery: () => invoke("recovery"),
  restoreRecovery: () => invoke("restore_recovery"),
  discardRecovery: () => invoke("discard_recovery"),
  forgetRecent: (path) => invoke("forget_recent", { path }),

  pickOpen: () => invoke("pick_open"),
  pickSave: (name, extension) => invoke("pick_save", { name, extension }),
  exportHtml: (path, pictures) => invoke("export_html", { path, pictures }),
  exportCsv: (path, options) => invoke("export_csv", { path, options }),
  openExported: () => invoke("open_exported"),

  pickMock: () => invoke("pick_mock"),
  saveMock: (path) => invoke("save_mock", { path }),
  loadMock: (path) => invoke("load_mock", { path }),
  goLive: () => invoke("go_live"),
};
