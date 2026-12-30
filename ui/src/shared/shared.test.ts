import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import type { Input } from "./bindings/Input";
import type { CueItem } from "./bindings/CueItem";
import type { FunctionGroup } from "./bindings/FunctionGroup";
import type { LogRow } from "./bindings/LogRow";
import { isProblem, logLabel, logOutcome, logText, matches, slotLabel, stampClock } from "./log";
import { droppedCommand, droppedItem, findFunction, holdOf, functionLabel, holdSeconds, itemLabel, paramValid, preview, setCatalog } from "./commands";
import { dayClock, duration, fold, length, parseClock, parseLength, parseViDate, today, viDate } from "./format";
import { has, t } from "./i18n";
import { GROUPS, filterInputs, kindLabel, remaining } from "./inputs";
import { ARROWS } from "./ptz";
import { VMIX_KEYS, vmixKey } from "./vmixKeys";
import { COLOR_CATEGORIES, categoryLabel, cueOverlayLabel, extraChannel, inputOptions, overlayWarning, searchRefs } from "./overlays";

const input = (number: number, title: string, kind = "Video"): Input => ({
  key: String(number),
  number,
  title,
  kind,
  group: "video",
  state: "paused",
  durationMs: 0,
  positionMs: 0,
  looping: false,
  muted: null,
  volume: null,
  tally: "off",
  overlays: [],
  items: [],
  selected: null,
  fields: [],
});

describe("định dạng", () => {
  it("bỏ dấu tiếng Việt", () => {
    expect(fold("Sân Vận Động ĐÀ NẴNG")).toBe("san van dong da nang");
  });
  it("hiện thời lượng", () => {
    expect([12_480, 184_000, 3_661_000].map(duration)).toEqual(["00:12", "03:04", "01:01:01"]);
  });
});

describe("thời lượng và giờ cue", () => {
  // Cùng bộ ví dụ với kiểm thử của parse_length trong lõi.
  it("đọc mọi cách viết", () => {
    const cases: [string, number][] = [
      ["15", 900],
      ["05:00", 300],
      ["5:07", 307],
      ["15'30", 930],
      ["15'00\"", 900],
      ["90:00", 5400],
      ["1:02:03", 3723],
      [" 00:00 ", 0],
    ];
    for (const [text, seconds] of cases) expect(parseLength(text), text).toBe(seconds);
    for (const text of ["", "abc", "1:60", "1:2:3:4", "-5", "1:60:00", "100:00:00", "99999999999"]) {
      expect(parseLength(text), text).toBeNull();
    }
  });
  it("ngày giờ kiểu Việt Nam", () => {
    expect(["19:30", "19h30", "19h", "7:05:09", "24:00", "1:60", "tối"].map(parseClock)).toEqual([
      70_200, 70_200, 68_400, 25_509, null, null, null,
    ]);
    expect(viDate("2026-12-28")).toBe("28/12/2026");
    expect(["28/12/2026", "1.2.2027", "31/02/2026", "12/28/2026", ""].map(parseViDate)).toEqual([
      "2026-12-28",
      "2027-02-01",
      null,
      null,
      null,
    ]);
  });
  it("viết lại đúng", () => {
    expect([length(300), length(3723), dayClock(86_400 + 600), dayClock(59_400)]).toEqual([
      "05:00",
      "01:02:03",
      "00:10:00",
      "16:30:00",
    ]);
    expect(today(new Date(2026, 0, 5, 23, 59))).toBe("2026-01-05");
  });
});

describe("lệnh vMix", () => {
  // Đọc thẳng danh mục trong lõi, để thêm hàm mà quên chuỗi thì kiểm thử báo.
  const source = readFileSync(join(import.meta.dirname, "../../../crates/domain/src/catalog.rs"), "utf8");
  const body = source.slice(source.lastIndexOf("catalog! {"));
  const names: string[] = [];
  let group = "transition" as FunctionGroup;
  const list = [...body.matchAll(/^    (\w+) \{|"(\w+)" (in|no) \[([\w ]*)\]/gm)].flatMap((m) => {
    if (m[1]) {
      group = m[1].toLowerCase() as FunctionGroup;
      return [];
    }
    names.push(m[2]!);
    const params = m[4]!.split(" ").filter(Boolean).map((p) => (p[0]!.toLowerCase() + p.slice(1)) as never);
    return [{ name: m[2]!, group, needsInput: m[3] === "in", params }];
  });
  setCatalog(list);

  it("hàm nào cũng có tên tiếng Việt, không trùng nhau", () => {
    expect(names.length).toBeGreaterThan(110);
    expect(names.filter((name) => functionLabel(name) === name && !has(`fn-${name}`))).toEqual([]);
    expect(new Set(names.map(functionLabel)).size).toBe(names.length);
    expect(functionLabel("OverlayInput3Out")).toBe("Tắt Overlay 3");
    expect(functionLabel("HàmLạ")).toBe("HàmLạ");
  });

  const clip = { ...input(7, "Phóng sự"), key: "k7", durationMs: 12_480 };
  it("thả video giữ hết video, thả nguồn tiếng thì bật tiếng", () => {
    const item = droppedCommand(clip, "Fade");
    expect(item).toMatchObject({ function: "Fade", holdMs: 12_480, params: { Duration: "1000" } });
    expect(itemLabel(item)).toBe("Fade: Phóng sự");
    expect(preview(item as Extract<CueItem, { type: "vmix" }>)).toBe("Function=Fade&Input=k7&Duration=1000");
    const list = { ...item, function: "SelectIndex", params: { Value: "3", Transition: "Cut" } };
    type Vmix = Extract<CueItem, { type: "vmix" }>;
    expect(preview(list as Vmix)).toBe("Function=SelectIndex&Input=k7&Value=3 → Function=Cut&Input=k7");
    expect(preview({ ...list, function: "SelectVideoList" } as Vmix)).toBe("Function=Cut&Input=k7");
    expect(droppedCommand({ ...clip, group: "audio" }, "Fade")).toMatchObject({ function: "AudioOn", holdMs: null });
  });
  it("thả một mục Video List thì chọn đúng mục đó và giữ đúng thời lượng của nó", () => {
    type Vmix = Extract<CueItem, { type: "vmix" }>;
    const entry = (name: string, durationMs: number | null) => ({ key: name, name, enabled: true, durationMs });
    const list = { ...clip, items: [entry("a.mp4", 90_000), entry("b.mp4", 30_000), entry("c.mp4", null)], selected: 1 };
    const item = droppedItem(list, 2, "Fade") as Vmix;
    expect(item).toMatchObject({ function: "SelectIndex", label: "b.mp4", holdMs: 30_000, input: { key: "k7" } });
    expect(preview(item)).toBe("Function=SelectIndex&Input=k7&Value=2 → Function=Fade&Input=k7");
    expect(droppedItem(list, 3, "Cut")).toMatchObject({ holdMs: null });
    expect(holdOf("Cut", list, {}), "lên cả danh sách thì theo mục đang chọn").toBe(12_480);
    // Chỉ đưa lên Preview thì không đụng tới tiếng.
    const quiet = droppedItem(list, 1, "PreviewInput") as Vmix;
    const sound = { fade: { on: true, ms: 500, level: 80 }, buses: ["A" as const] };
    expect(preview(quiet, sound)).toBe("Function=SelectIndex&Input=k7&Value=1 → Function=PreviewInput&Input=k7");
    expect(paramValid("effect", "PreviewInput")).toBe(true);
  });
  it("cộng thời lượng như lõi", () => {
    const cut = droppedCommand({ ...clip, durationMs: 0 }, "Cut");
    expect(holdSeconds([droppedCommand(clip, "Cut"), cut], 5)).toBe(18);
    expect(holdSeconds([], 5)).toBeNull();
  });
  it("xem trước lệnh có fade âm lượng", () => {
    type Vmix = Extract<CueItem, { type: "vmix" }>;
    const fade = { on: true, ms: 500, level: 80 };
    const cut = droppedCommand(clip, "Cut") as Vmix;
    const [zero, back] = ["Function=SetVolume&Input=k7&Value=0", "Function=SetVolumeFade&Input=k7&Value=80,500"];
    expect(preview(cut, { fade, buses: [] })).toBe(`${zero} → Function=Cut&Input=k7 → ${back}`);
    expect(preview({ ...cut, noFade: true }, { fade, buses: [] })).toBe("Function=Cut&Input=k7");
    expect(preview(cut, { fade: { ...fade, on: false }, buses: [] })).toBe("Function=Cut&Input=k7");
    const item = { ...cut, function: "SelectIndex", params: { Value: "3" } };
    expect(preview(item, { fade, buses: [] })).toBe("Function=SelectIndex&Input=k7&Value=3");
    expect(preview({ ...item, params: { Value: "3", Transition: "Cut" } }, { fade, buses: [] })).toBe(
      `Function=SelectIndex&Input=k7&Value=3 → ${zero} → Function=Cut&Input=k7 → ${back}`,
    );
  });
  it("xem trước lệnh có định tuyến bus", () => {
    const cut = droppedCommand(clip, "Cut") as Extract<CueItem, { type: "vmix" }>;
    const fade = { on: true, ms: 500, level: 80 };
    const buses = ["A" as const, "C" as const];
    const routed = "Function=AudioBusOn&Input=k7&Value=A → Function=AudioBusOn&Input=k7&Value=C";
    expect(preview(cut, { fade: { ...fade, on: false }, buses })).toBe(`Function=Cut&Input=k7 → ${routed}`);
    expect(preview(cut, { fade, buses }).endsWith(`Value=80,500 → ${routed}`)).toBe(true);
    expect(preview({ ...cut, noFade: true }, { fade, buses })).toBe(`Function=Cut&Input=k7 → ${routed}`);
    expect(preview({ ...cut, noFade: true, noBus: true }, { fade, buses })).toBe("Function=Cut&Input=k7");
    expect(preview({ ...cut, function: "PreviewInput" }, { fade, buses })).toBe("Function=PreviewInput&Input=k7");
    expect(preview({ ...cut, input: null, noFade: true }, { fade, buses })).toBe("Function=Cut");
  });
  it("phím tắt vMix", () => {
    const inputs = [input(1, "Cam 1"), input(10, "Replay")];
    const press = (code: string, mods: { shiftKey?: boolean; ctrlKey?: boolean } = {}) => {
      const item = vmixKey({ code, shiftKey: false, ctrlKey: false, ...mods }, inputs);
      return item !== null && typeof item === "object" ? preview(item as Extract<CueItem, { type: "vmix" }>, { fade: { on: true, ms: 500, level: 80 }, buses: ["A"] }) : item;
    };
    expect(press("Digit1")).toBe("Function=PreviewInput&Input=1");
    expect(press("Digit0")).toBe("Function=PreviewInput&Input=10");
    expect(press("F10")).toBe("Function=Cut&Input=10");
    expect(press("F3")).toBe(3);
    expect(press("KeyC")).toBe("Function=Cut");
    expect(press("Enter", { ctrlKey: true })).toBe("Function=Cut");
    expect(press("Space")).toBe("Function=PlayPause&Input=0");
    expect(press("KeyL", { shiftKey: true })).toBe("Function=Loop&Input=-1");
    // Ctrl+C, Ctrl+R là việc của app; Enter một mình là bấm nút; Shift+F10 mở menu.
    const none: [string, object][] = [["KeyC", { ctrlKey: true }], ["KeyR", { ctrlKey: true }], ["Enter", {}], ["F10", { shiftKey: true }], ["F11", {}], ["Digit1", { shiftKey: true }], ["KeyP", {}]];
    for (const [code, mods] of none) expect(press(code, mods), code).toBeNull();
    expect(VMIX_KEYS.filter(({ id }) => !has(`keys-${id}`))).toEqual([]);
  });
  it("chặn tham số sai", () => {
    expect(paramValid("duration", "10001")).toBe(false);
    expect(paramValid("volumeFade", "40,800")).toBe(true);
    expect(paramValid("volumeFade", "140,800")).toBe(false);
    expect(paramValid("timespan", "5:00")).toBe(false);
    expect(paramValid("effect", "Play")).toBe(false);
    expect(findFunction("SetVolumeFade")?.params).toEqual(["volumeFade"]);
  });
});

describe("overlay", () => {
  const ref = (number: number, title = `Input ${number}`) => ({ key: `k${number}`, number, title, kind: "GT" });
  const logo = { channel: 1, input: ref(1, "Logo"), active: true, mode: "always" as const };

  it("báo trước overlay của cue sẽ không hiện", () => {
    const own = { channel: 1, input: ref(2, "Bảng tên") };
    const borrowed = { channel: 1, input: null };
    const known = new Set(["k1", "k2"]);
    expect(overlayWarning(own, [logo], known)).toBe("blocked");
    expect(overlayWarning(own, [{ ...logo, mode: "yieldToCue" }], known)).toBeNull();
    expect(overlayWarning(own, [{ ...logo, active: false }], known)).toBeNull();
    expect(overlayWarning(borrowed, [logo], known)).toBeNull();
    expect(overlayWarning(borrowed, [], known)).toBe("noInput");
    expect(overlayWarning(own, [], new Set(["k1"]))).toBe("missing");
    expect(overlayWarning(own, [], null)).toBeNull();
    expect(cueOverlayLabel(borrowed, [logo])).toBe("Overlay 1: Logo");
    expect(cueOverlayLabel(borrowed, [])).toBe("Overlay 1");
  });
  it("input đang chọn mà vMix không còn vẫn hiện", () => {
    const live = [{ ...input(3, "Cam 3"), key: "k3" }];
    expect(inputOptions(ref(9), live, [ref(5)]).map((r) => r.key)).toEqual(["k9", "k3"]);
    expect(inputOptions(ref(5), null, [ref(5), ref(6)]).map((r) => r.key)).toEqual(["k5", "k6"]);
  });
  it("tìm input để gán: không dấu, đúng số", () => {
    const list = [input(4, "[5] Dẫn chương trình"), input(5, "[6] Khách Bình An"), input(15, "Bảng tỷ số")].map((i) => ({ ...i, key: `k${i.number}` }));
    const found = (query: string) => searchRefs(inputOptions(null, list, []), query).map((r) => r.number);
    expect(found("binh an")).toEqual([5]);
    expect(found("5")).toEqual([4, 5]);
    expect(found("15")).toEqual([15]);
    expect(found("")).toEqual([4, 5, 15]);
  });
  it("kênh gợi ý cho overlay thêm", () => {
    const row = (channel: number, active = false) => ({ channel, active, mode: "always" as const, input: ref(1) });
    const all = [1, 2, 3, 4, 5, 6, 7, 8];
    expect(extraChannel({ auto: true, channels: [row(1), row(2)], extras: [] })).toBe(3);
    expect(extraChannel({ auto: true, channels: all.map((n) => row(n, n > 6)), extras: [] })).toBe(6);
    expect(extraChannel({ auto: true, channels: [], extras: [{ id: "a", channel: 5, input: ref(1) }] })).toBe(5);
  });
  it("nhãn danh mục", () => {
    expect(categoryLabel("Custom2", {})).toBe("Custom 2");
    expect(categoryLabel("Red", {})).toBe("Đỏ");
    expect(categoryLabel("Red", { Red: "Khách mời" })).toBe("Khách mời");
  });
});

describe("tìm input", () => {
  const list = [input(1, "Bóng đá trẻ"), input(12, "Bảng tên", "GT"), input(2, "Cam 1", "Capture")];
  const numbers = (query: string) => filterInputs(list, query).map((i) => i.number);
  it("không cần gõ dấu", () => expect(numbers("bong da")).toEqual([1]));
  it("theo số thì phải đúng cả số", () => expect(numbers("12")).toEqual([12]));
  it("theo loại", () => expect(numbers("title")).toEqual([12]));
  it("ô trống giữ nguyên danh sách", () => expect(numbers("  ")).toEqual([1, 12, 2]));
});

describe("nhật ký", () => {
  const at = "2026-12-28 19:30:05.123";
  const command = (change: object) =>
    ({ at, event: "command", source: "show", function: "Cut", item: "Bóng đá trẻ", request: "Function=Cut", outcome: "done", took_ms: 3, ...change }) as LogRow;
  it("viết từng dòng cho người đọc", () => {
    expect(logLabel(command({}))).toBe("Cut: Bóng đá trẻ");
    expect(logLabel(command({ function: "OverlayInput1Out", item: "" }))).toBe("Tắt Overlay 1");
    // Dòng do bản trước ghi không có tên hàm.
    expect(logLabel(command({ function: "", item: "" }))).toBe("Function=Cut");
    expect(logLabel({ at, event: "cue", number: 2, name: "Phỏng vấn" })).toBe("Vào cue 2: Phỏng vấn");
    expect(logLabel({ at, event: "alarm", note: "missed" })).toContain("Tới giờ hẹn nhưng không phát");
    expect(logOutcome(command({ outcome: "bus" }))).toBe("Thiếu bus");
    expect([0, 3, 9].map(slotLabel)).toEqual(["Program", "Overlay 3", "Fade to Black"]);
  });
  it("lọc không cần gõ dấu, lỗi thì tính cả chưa rõ kết quả", () => {
    expect(matches(logText(command({})), "bong da xong")).toBe(true);
    expect(matches(logText(command({})), "bong ro")).toBe(false);
    expect(["done", "mock", "locked", "unknown", "late"].map((outcome) => isProblem(command({ outcome })))).toEqual([
      false, false, false, true, true,
    ]);
  });
  it("khác ngày đang xem thì kèm ngày", () => {
    expect(stampClock(at, "2026-12-28")).toBe("19:30:05");
    expect(stampClock(at, "2026-12-28", true)).toBe("19:30:05.123");
    expect(stampClock(at, "2026-12-29")).toBe("28/12 19:30:05");
  });
});

describe("chuỗi giao diện", () => {
  const root = join(import.meta.dirname, "..");
  const sources = readdirSync(root, { recursive: true, encoding: "utf8" })
    .filter((file) => /\.tsx?$/.test(file) && !file.includes(".test."))
    .map((file) => readFileSync(join(root, file), "utf8"))
    .join("\n");

  it("mọi mã dùng trong giao diện đều có chuỗi", () => {
    const used = [...sources.matchAll(/\bt\("([\w-]+)"/g)].map((m) => m[1]!);
    expect(used.length).toBeGreaterThan(20);
    expect(used.filter((id) => !has(id))).toEqual([]);
  });

  it("mọi giá trị lõi trả về đều có chuỗi", () => {
    const variants = (type: string) => {
      const source = readFileSync(join(root, "shared/bindings", `${type}.ts`), "utf8");
      return [...source.matchAll(/"(\w+)"/g)].map((m) => m[1]!);
    };
    const ids = [
      ...GROUPS.map((g) => `group-${g}`),
      ...variants("Phase").map((v) => `phase-${v}`),
      ...variants("PlayState").map((v) => `state-${v}`),
      ...variants("CameraState").flatMap((v) => [`camera-${v}`, `camera-${v}-help`]),
      ...variants("ViscaWire").map((v) => `camera-wire-${v}`),
      ...variants("TrackState").flatMap((v) => [`track-${v}`, `track-${v}-help`]),
      ...variants("TrackProblem").map((v) => `track-problem-${v}`),
      ...variants("TrackOnAir").flatMap((v) => [`track-on-air-${v}`, `track-on-air-${v}-help`]),
      ...variants("TrackLost").map((v) => `track-when-lost-${v}`),
      ...variants("TallyProtocol").flatMap((v) => [`tally-protocol-${v}`, `tally-protocol-${v}-help`]),
      ...variants("TallyWhen").map((v) => `tally-when-${v}`),
      ...variants("Tally").map((v) => `tally-lit-${v}`),
      ...variants("RuleProblem").map((v) => `tally-out-missing-${v}`),
      ...variants("ControlFileError").map((v) => `assign-file-${v}`),
      ...variants("SignalMode").map((v) => `assign-mode-${v}`),
      ...variants("ActionKind").map((v) => `do-kind-${v}`),
      ...variants("ActionGroup").map((v) => `do-group-${v}`),
      ...variants("DeviceKind").flatMap((v) => [`devices-tab-${v}`, `devices-use-${v}`, `devices-use-${v}-help`, `virtual-${v}`, `assign-learn-${v}`]),
      ...ARROWS.flatMap((arrow) => (arrow ? [`ptz-${arrow.id}`] : [])),
      ...["zoomin", "zoomout", "focusfar", "focusnear"].map((v) => `ptz-${v}`),
      ...["note", "cc", "program", "pitch", "button", "axis"].map((v) => `control-${v}`),
      ...["vmix", "ptz", "replay", "mixer"].flatMap((v) => [`panel-${v}`, `panel-${v}-toggle`]),
      ...["PTZMove", "PTZHome", "PTZFocusAuto", "PTZPreset", "PTZStore"].map((v) => `fn-${v}`),
      ...variants("AfterCue").map((v) => `after-${v}`),
      ...variants("CueColor").map((v) => `color-${v}`),
      ...variants("FunctionGroup").map((v) => `fngroup-${v}`),
      ...variants("ParamKind").map((v) => `param-${v}`),
      ...variants("CsvColumn").map((v) => `plan-col-${v}`),
      ...variants("CsvSeparator").map((v) => `export-separator-${v}`),
      ...variants("Outcome").filter((v) => v !== "done").map((v) => `outcome-${v}`),
      ...variants("OverlayMode").flatMap((v) => [`overlay-${v}`, `overlay-${v}-help`]),
      ...COLOR_CATEGORIES.map((id) => `category-${id}`),
      ...["blocked", "noInput", "missing"].map((v) => `cue-overlay-${v}`),
      ...variants("ImportNoteCode").map((v) => `import-${v}`),
      ...variants("FileErrorCode").map((v) => `file-${v}`),
      ...variants("EditError").map((v) => `edit-${v}`),
      ...variants("VmixErrorCode").flatMap((v) => [`error-${v}`, `error-${v}-help`]),
      ...variants("Outcome").map((v) => `log-outcome-${v}`),
      ...variants("Source").map((v) => `log-source-${v}`),
      ...variants("AirEnd").filter((v) => v !== "ended").map((v) => `log-end-${v}`),
      ...["opened", "go", "pause", "resume", "stop", "end", "alarm", "cue"].map((v) => `log-event-${v}`),
      ...variants("ScanError").map((v) => `scan-${v}`),
      ...variants("AllowError").map((v) => `allow-error-${v}`),
      ...variants("WebError").flatMap((v) => [`web-error-${v}`, `web-error-${v}-help`]),
      ...variants("ReplayTimes").map((v) => `replay-times-${v}`),
      ...variants("State").map((v) => `background-title-${v}`),
      ...variants("ThumbSource").map((v) => `settings-thumbs-${v}`),
      ...["general", "vmix", "play", "tally", "thumbs", "web", "keys", "log"].map((v) => `settings-tab-${v}`),
      ...["empty-commands", "empty-air", "export-name-commands", "export-name-air"].map((v) => `log-${v}`),
    ];
    expect(ids.length).toBeGreaterThan(90);
    expect(ids.filter((id) => !has(id))).toEqual([]);
  });

  it("mọi hành động gán được đều có tên, có số thì có nhãn", () => {
    // Đọc thẳng danh mục trong lõi, để thêm hành động mà quên chuỗi thì kiểm thử báo.
    const source = readFileSync(join(root, "../../crates/control-input/src/action.rs"), "utf8");
    const body = source.slice(source.indexOf("\nactions! {"), source.indexOf("#[cfg(test)]"));
    let group = "";
    const actions = [...body.matchAll(/^    (\w+) \{|"(\w+)" \[([^\]]*)\]/gm)].flatMap((m) => {
      if (m[1]) group = m[1].toLowerCase();
      return m[2] ? [{ id: `${group}-${m[2]}`, numbered: /\d/.test(m[3]!) }] : [];
    });
    expect(actions.length).toBe(82);
    expect(actions.filter(({ id }) => !has(`do-${id}`))).toEqual([]);
    expect(actions.filter(({ id, numbered }) => numbered && !has(`do-number-${id}`))).toEqual([]);
  });

  it("loại input lạ hiện tên gốc", () => expect(kindLabel("Loại9")).toBe("Loại9"));
  it("điền giá trị, không chèn ký tự ẩn", () => {
    expect(t("status-inputs", { count: 98 })).toBe("98 input");
  });
});

describe("thời gian còn lại", () => {
  const clip = { ...input(7, "Phóng sự"), durationMs: 60_000, positionMs: 10_000 };
  it("đếm tiếp từ lúc lõi đọc vị trí", () => {
    const running = { ...clip, state: "running" as const };
    expect(remaining(running, 1000, 6000)).toBe(45_000);
    expect(remaining(running, 0, 6000)).toBe(50_000);
    expect(remaining(running, 6000, 1000), "đồng hồ lùi").toBe(50_000);
    expect(remaining(running, 1000, 999_000)).toBe(0);
    expect(remaining({ ...running, looping: true }, 1000, 56_000)).toBe(55_000);
  });
  it("chỉ hiện khi có gì để đếm", () => {
    expect(remaining(clip, 0, 6000), "đang dừng").toBe(50_000);
    expect(remaining({ ...clip, positionMs: 0 }, 0, 0)).toBeNull();
    expect(remaining({ ...clip, state: "completed" }, 0, 0)).toBeNull();
    expect(remaining({ ...clip, state: "running", durationMs: 0 }, 0, 0)).toBeNull();
  });
});
