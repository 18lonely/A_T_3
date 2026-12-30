import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import type { CueItem } from "../shared/bindings/CueItem";
import type { FunctionGroup } from "../shared/bindings/FunctionGroup";
import type { HttpMethod } from "../shared/bindings/HttpMethod";
import type { Input } from "../shared/bindings/Input";
import type { InputRef } from "../shared/bindings/InputRef";
import type { ParamKind } from "../shared/bindings/ParamKind";
import type { ShowInfo } from "../shared/bindings/ShowInfo";
import {
  allFunctions,
  BUSES,
  carriesSound,
  chosenItem,
  commandSet,
  defaultParams,
  effects,
  findFunction,
  findInput,
  functionLabel,
  holdOf,
  newCommand,
  paramKey,
  paramValid,
  preview,
  putsOnAir,
  type VmixBody,
} from "../shared/commands";
import { duration, fold, length, parseLength } from "../shared/format";
import { t } from "../shared/i18n";
import { AddIcon, DoneIcon, GROUP_ICONS, ManualIcon } from "../shared/icons";
import { kindLabel } from "../shared/inputs";
import { categoryLabel, COLOR_CATEGORIES, CUSTOM_CATEGORIES, inputOptions, refId } from "../shared/overlays";
import { Thumb, useAnyThumb } from "../shared/thumbs";
import { Field, Tabs } from "../shared/ui";

const GROUPS: FunctionGroup[] = [
  "transition",
  "monitor",
  "playback",
  "overlay",
  "audio",
  "title",
  "list",
  "layer",
  "output",
];
const METHODS: HttpMethod[] = ["GET", "POST", "PUT", "PATCH", "DELETE"];
type EditableType = "vmix" | "http" | "text";

const DRAFTS: Record<EditableType, () => CueItem> = {
  vmix: () => newCommand("Cut", null),
  http: () => ({ id: "", label: "", type: "http", method: "GET", url: "", contentType: "application/json", body: "" }),
  text: () => ({ id: "", label: "", type: "text" }),
};

interface Props {
  /** Lệnh đang sửa, `null` khi thêm mới. */
  item: CueItem | null;
  info: ShowInfo;
  inputs: Input[] | null;
  used: InputRef[];
  onPending: (pending: boolean) => void;
  /** Chạy thử lệnh đang soạn. Trả về lý do nếu không chạy được. */
  onTry: (item: CueItem) => Promise<string | null>;
  onSubmit: (items: CueItem[]) => void;
  /** Thôi sửa, quay về thêm mới. */
  onCancel: () => void;
}

export function CommandBuilder({ item, info, inputs, used, onPending, onTry, onSubmit, onCancel }: Props) {
  const [draft, setDraft] = useState<CueItem>(() => item ?? DRAFTS.vmix());
  const [holdText, setHoldText] = useState(() => hold(draft));
  const [tried, setTried] = useState(false);
  /** Kết quả chạy thử của đúng bản nháp `of`. Sửa bản nháp thì kết quả cũ hết ý nghĩa. */
  const [trial, setTrial] = useState<{ of: CueItem; error: string | null } | null>(null);
  const type = draft.type as EditableType;

  // Khi thêm mới, chỉ đổi loại lệnh thì chưa có gì để mất.
  const touched = item
    ? JSON.stringify(draft) !== JSON.stringify(item) || holdText !== hold(item)
    : draft.label !== "" ||
      (draft.type === "vmix" && draft.input !== null) ||
      (draft.type === "http" && (draft.url !== "" || draft.body !== ""));
  useEffect(() => {
    onPending(touched);
    return () => onPending(false);
  }, [touched, onPending]);

  const patch = (change: object) => setDraft((current) => ({ ...current, ...change }) as CueItem);
  const reset = (next: CueItem) => {
    setDraft(next);
    setHoldText(hold(next));
    setTried(false);
  };
  const submit = (items: CueItem[]) => {
    onSubmit(items);
    // Giữ kiểu lệnh vừa dùng, vì thường thêm nhiều lệnh cùng loại liên tiếp.
    if (!item) reset(draft.type === "vmix" ? newCommand(draft.function, null) : DRAFTS[type]());
  };

  const seconds = holdText.trim() === "" ? null : parseLength(holdText);
  const live = draft.type === "vmix" && draft.input && inputs ? findInput(inputs, draft.input) : null;
  // Input không có tiếng thì app không gửi lệnh nào về tiếng.
  const sound = live?.muted !== null ? info : null;
  const problem = check(draft) ?? (holdText.trim() !== "" && seconds === null ? badParam("command-hold") : null);

  return (
    <form
      className="builder"
      onSubmit={(event) => {
        event.preventDefault();
        event.stopPropagation();
        setTried(true);
        if (problem) return;
        const holdMs = seconds === null ? null : seconds * 1000;
        // Độ dài video có lẻ mili giây, chỉ thay khi người dùng thật sự sửa ô này.
        const keepHold = draft.type !== "vmix" || holdText === hold(draft);
        submit([keepHold ? draft : { ...draft, holdMs }]);
      }}
    >
      <h3>{item ? t("command-editing") : t("command-new")}</h3>
      {!item && (
        <Tabs
          value={type}
          onChange={(next) => reset(DRAFTS[next]())}
          options={[
            { value: "vmix", label: t("command-type-vmix") },
            { value: "http", label: t("command-type-http") },
            { value: "text", label: t("command-type-text") },
          ]}
        />
      )}

      {draft.type === "vmix" && (
        <>
          <Field label={t("command-function")}>
            <select
              value={draft.function}
              onChange={(e) => {
                const name = e.target.value;
                const input = findFunction(name)?.needsInput ? draft.input : null;
                const source = input && inputs && findInput(inputs, input);
                const params = defaultParams(name);
                const own = source ? holdOf(name, source, params) : null;
                const holdMs = putsOnAir(name) ? (name === "SelectIndex" ? own : (draft.holdMs ?? own)) : null;
                const next = { ...draft, function: name, params, input, holdMs };
                setDraft(next);
                setHoldText(hold(next));
              }}
            >
              {!findFunction(draft.function) && <option>{draft.function}</option>}
              {GROUPS.map((group) => (
                <optgroup key={group} label={t(`fngroup-${group}`)}>
                  {allFunctions()
                    .filter((f) => f.group === group)
                    .map((f) => (
                      <option key={f.name} value={f.name}>
                        {functionLabel(f.name)}
                      </option>
                    ))}
                </optgroup>
              ))}
            </select>
          </Field>
          {findFunction(draft.function)?.needsInput !== false && (
            <InputPicker
              value={draft.input}
              inputs={inputs}
              used={used}
              onChange={(ref, source) => {
                const holdMs = source ? holdOf(draft.function, source, draft.params) : draft.holdMs;
                const next = { ...draft, input: ref, holdMs };
                setDraft(next);
                setHoldText(hold(next));
              }}
            />
          )}
          {findFunction(draft.function)?.params.map((kind) =>
            kind === "index" && draft.function === "SelectIndex" && live && live.items.length > 0 ? (
              <Field key={kind} label={t("param-item")}>
                <select
                  value={draft.params.Value ?? ""}
                  onChange={(e) => {
                    const params = { ...draft.params, Value: e.target.value };
                    // Chữ trên nút đang là tên mục cũ thì đổi theo. Chữ người dùng tự đặt thì giữ.
                    const old = chosenItem(live, draft.params)?.name.slice(0, 100);
                    const label = draft.label === old ? (chosenItem(live, params)?.name.slice(0, 100) ?? "") : draft.label;
                    const next = { ...draft, label, params, holdMs: holdOf("SelectIndex", live, params) };
                    setDraft(next);
                    setHoldText(hold(next));
                  }}
                >
                  {!chosenItem(live, draft.params) && <option>{draft.params.Value}</option>}
                  {live.items.map((entry, index) => (
                    <option key={index} value={index + 1}>
                      {index + 1}. {entry.name}
                      {entry.durationMs !== null && ` · ${duration(entry.durationMs)}`}
                    </option>
                  ))}
                </select>
              </Field>
            ) : (
              <ParamField
                key={kind}
                kind={kind}
                value={draft.params[paramKey(kind)] ?? ""}
                onChange={(value) => patch({ params: { ...draft.params, [paramKey(kind)]: value } })}
              />
            ),
          )}
          <div className="builder-pair">
            <Field label={t("command-label")}>
              <input
                maxLength={100}
                placeholder={t("command-label-example")}
                value={draft.label}
                onChange={(e) => patch({ label: e.target.value })}
              />
            </Field>
            {putsOnAir(draft.function) && (
              <Field label={t("command-hold")} help={t("command-hold-help", { seconds: info.stillSeconds })}>
                <input value={holdText} onChange={(e) => setHoldText(e.target.value)} />
              </Field>
            )}
          </div>
          <label className="check">
            <input type="checkbox" checked={draft.asText} onChange={(e) => patch({ asText: e.target.checked })} />
            {t("command-as-text")}
          </label>
          {info.fade.on && carriesSound(draft as VmixBody) && (
            <label className="check">
              <input type="checkbox" checked={draft.noFade} onChange={(e) => patch({ noFade: e.target.checked })} />
              {t("command-no-fade")}
            </label>
          )}
          {info.buses.length > 0 && carriesSound(draft as VmixBody) && (
            <label className="check">
              <input type="checkbox" checked={draft.noBus} onChange={(e) => patch({ noBus: e.target.checked })} />
              {t("command-no-bus")}
            </label>
          )}
          <div className="sent">
            <span>{t("command-sent")}</span>
            <code>{preview(draft as VmixBody, sound)}</code>
          </div>
        </>
      )}

      {draft.type === "http" && (
        <>
          <div className="builder-http">
            <Field label={t("command-method")}>
              <select value={draft.method} onChange={(e) => patch({ method: e.target.value })}>
                {METHODS.map((method) => (
                  <option key={method}>{method}</option>
                ))}
              </select>
            </Field>
            <Field label={t("command-url")}>
              <input
                spellCheck={false}
                placeholder="http://192.168.1.50/api/light?on=1"
                value={draft.url}
                onChange={(e) => patch({ url: e.target.value })}
              />
            </Field>
          </div>
          {draft.method !== "GET" && (
            <>
              <Field label={t("command-content-type")}>
                <input value={draft.contentType} onChange={(e) => patch({ contentType: e.target.value })} />
              </Field>
              <Field label={t("command-body")}>
                <textarea rows={4} spellCheck={false} value={draft.body} onChange={(e) => patch({ body: e.target.value })} />
              </Field>
            </>
          )}
          <Field label={t("command-label")}>
            <input maxLength={100} value={draft.label} onChange={(e) => patch({ label: e.target.value })} />
          </Field>
        </>
      )}

      {draft.type === "text" && (
        <Field label={t("command-text")}>
          <textarea rows={3} maxLength={500} value={draft.label} onChange={(e) => patch({ label: e.target.value })} />
        </Field>
      )}

      {tried && problem && (
        <p className="warn" role="alert">
          {problem}
        </p>
      )}
      {trial?.of === draft && (
        <p className={trial.error ? "warn" : "muted"} role="status">
          {trial.error ? t("command-try-failed", { reason: trial.error }) : t("command-try-done")}
        </p>
      )}
      <div className="builder-actions">
        <button className="primary">
          {item ? <DoneIcon aria-hidden /> : <AddIcon aria-hidden />}
          {item ? t("command-update") : t("command-submit")}
        </button>
        {draft.type !== "text" && (
          <button
            type="button"
            title={t("command-try-help")}
            onClick={async () => {
              setTried(true);
              if (problem) return;
              setTrial(null);
              setTrial({ of: draft, error: await onTry(draft) });
            }}
          >
            <ManualIcon aria-hidden />
            {t("command-try")}
          </button>
        )}
        {!item && draft.type === "vmix" && (
          <button
            type="button"
            title={t("command-set-help")}
            disabled={!draft.input}
            onClick={() => {
              const ref = draft.input!;
              const source = inputs && findInput(inputs, ref);
              submit(source ? commandSet(source) : commandSet(asInput(ref)));
            }}
          >
            {t("command-set")}
          </button>
        )}
        {(item || touched) && (
          <button type="button" onClick={() => (item ? onCancel() : reset(DRAFTS[type]()))}>
            {t("action-cancel")}
          </button>
        )}
      </div>
    </form>
  );
}

const hold = (item: CueItem) => (item.type === "vmix" && item.holdMs !== null ? length(item.holdMs / 1000) : "");
const badParam = (label: string) => t("command-bad-param", { field: t(label) });

/** Input chỉ còn tham chiếu trong kế hoạch, vMix chưa nối. */
const asInput = (ref: InputRef): Input => ({
  ...ref,
  group: "other",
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

function check(item: CueItem): string | null {
  if (item.type === "text") return item.label.trim() ? null : t("command-missing-text");
  if (item.type === "http") return /^https?:\/\/[^\s/]/i.test(item.url.trim()) ? null : t("command-missing-url");
  if (item.type !== "vmix") return null;
  const spec = findFunction(item.function);
  if (spec?.needsInput && !item.input) return t("command-missing-input");
  const bad = spec?.params.find((kind) => !paramValid(kind, item.params[paramKey(kind)] ?? ""));
  return bad ? badParam(`param-${bad}`) : null;
}

function ParamField({ kind, value, onChange }: { kind: ParamKind; value: string; onChange: (value: string) => void }) {
  const label = t(`param-${kind}`);
  const options =
    kind === "effect"
      ? effects()
      : kind === "bus"
        ? (BUSES as string[])
        : kind === "category"
          ? [...COLOR_CATEGORIES, ...CUSTOM_CATEGORIES]
          : null;
  return (
    <Field label={label}>
      {options ? (
        <select value={value} onChange={(e) => onChange(e.target.value)}>
          {!options.includes(value) && <option>{value}</option>}
          {options.map((option) => (
            <option key={option} value={option}>
              {kind === "effect" ? functionLabel(option) : kind === "category" ? categoryLabel(option, {}) : option}
            </option>
          ))}
        </select>
      ) : (
        <input
          aria-invalid={!paramValid(kind, value)}
          maxLength={kind === "text" ? 2000 : 500}
          value={value}
          onChange={(e) => onChange(e.target.value)}
        />
      )}
    </Field>
  );
}

function InputPicker(props: {
  value: InputRef | null;
  inputs: Input[] | null;
  used: InputRef[];
  onChange: (ref: InputRef, source: Input | null) => void;
}) {
  const { value, inputs, used, onChange } = props;
  const id = useId();
  const list = useRef<HTMLUListElement>(null);
  const pictures = useAnyThumb();
  const [query, setQuery] = useState("");
  const options = useMemo(() => inputOptions(value, inputs, used), [inputs, used, value]);
  const words = fold(query).split(/\s+/).filter(Boolean);
  const found = options.filter((ref) => {
    const text = fold(`${ref.title} ${kindLabel(ref.kind)}`);
    return words.every((word) => text.includes(word) || String(ref.number) === word);
  });
  const at = value ? found.findIndex((ref) => refId(ref) === refId(value)) : -1;
  const pick = (ref: InputRef) => onChange(ref, (inputs && findInput(inputs, ref)) ?? null);

  // Cuộn trong danh sách thôi. `scrollIntoView` sẽ kéo theo cả hộp thoại.
  useLayoutEffect(() => {
    const box = list.current!;
    const row = box.children[at] as HTMLElement | undefined;
    if (!row) return;
    const top = row.offsetTop;
    if (top < box.scrollTop) box.scrollTop = top - 4;
    else if (top + row.offsetHeight > box.scrollTop + box.clientHeight) box.scrollTop = top + row.offsetHeight - box.clientHeight + 4;
  }, [at]);

  const onKeyDown = (event: KeyboardEvent) => {
    const next = { ArrowDown: at + 1, ArrowUp: at < 0 ? 0 : at - 1, Home: 0, End: found.length - 1 }[event.key];
    if (next === undefined) return;
    event.preventDefault();
    const ref = found[Math.max(0, Math.min(next, found.length - 1))];
    if (ref) pick(ref);
  };

  return (
    <div className="field">
      <span>{t("command-input")}</span>
      <input
        type="search"
        aria-label={t("command-input-search")}
        placeholder={t("command-input-search")}
        value={query}
        onChange={(e) => setQuery(e.target.value)}
        onKeyDown={(e) => {
          // Enter ở ô tìm chọn kết quả đầu, không gửi cả biểu mẫu.
          if (e.key !== "Enter") return;
          e.preventDefault();
          if (found[0]) pick(found[0]);
        }}
      />
      <ul
        ref={list}
        className="input-list"
        role="listbox"
        tabIndex={0}
        data-pictures={pictures}
        aria-label={t("command-input")}
        aria-activedescendant={at < 0 ? undefined : `${id}-${at}`}
        onKeyDown={onKeyDown}
      >
        {found.map((ref, index) => {
          const Icon = GROUP_ICONS[(inputs && findInput(inputs, ref))?.group ?? "other"];
          return (
            <li key={refId(ref)} id={`${id}-${index}`} role="option" aria-selected={index === at} title={ref.title} onClick={() => pick(ref)}>
              <span className="input-picture">
                <Thumb inputKey={ref.key} fallback={<Icon aria-hidden />} />
              </span>
              <b>{ref.number}</b>
              <span>{ref.title}</span>
            </li>
          );
        })}
      </ul>
      {found.length === 0 && options.length > 0 && <small>{t("command-input-no-match")}</small>}
      {!inputs && <small>{t("command-input-none")}</small>}
    </div>
  );
}
