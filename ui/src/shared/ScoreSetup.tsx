import { useEffect, useRef, useState, type CSSProperties } from "react";
import type { ScoreField } from "./bindings/ScoreField";
import type { ScoreRules } from "./bindings/ScoreRules";
import type { ScoreSide } from "./bindings/ScoreSide";
import type { ScoreStyle } from "./bindings/ScoreStyle";
import type { ScoreView } from "./bindings/ScoreView";
import type { Scoring } from "./bindings/Scoring";
import type { SportSpec } from "./bindings/SportSpec";
import type { TitleInput } from "./bindings/TitleInput";
import type { TitleKind } from "./bindings/TitleKind";
import type { TitlesView } from "./bindings/TitlesView";
import { t } from "./i18n";
import { AddIcon, DeleteIcon, RefreshIcon, WarningIcon } from "./icons";
import { clockText, parseClockText, scoreError, SIDES, type ScoreBackend } from "./score";
import { ScoreGraphic, STYLES } from "./ScoreGraphic";
import { ParsedInput, RemoveButton, Segmented } from "./ui";

type OnError = (title: string, body: string) => void;

/** Ô chữ chỉ gửi khi gõ xong. Máy khác đổi giá trị giữa lúc đang gõ thì chữ đang gõ được giữ. */
function DraftInput(props: { label: string; value: string; maxLength: number; onSave: (value: string) => void }) {
  const [draft, setDraft] = useState<string | null>(null);
  const save = () => {
    if (draft !== null && draft !== props.value) props.onSave(draft);
    setDraft(null);
  };
  return (
    <input
      aria-label={props.label}
      maxLength={props.maxLength}
      value={draft ?? props.value}
      onChange={(event) => setDraft(event.target.value)}
      onBlur={save}
      onKeyDown={(event) => event.key === "Enter" && event.currentTarget.blur()}
    />
  );
}

const GROUPS: Scoring[] = ["goals", "points", "sets", "tennis", "darts", "rounds"];

/** Chọn môn, đặt luật và hai đội. */
export function ScoreMatch({ backend, view, onError }: { backend: ScoreBackend; view: ScoreView; onError: OnError }) {
  const [sports, setSports] = useState<SportSpec[]>([]);
  useEffect(() => void backend.sports().then(setSports, () => {}), [backend]);
  const spec = sports.find((one) => one.sport === view.sport);
  return (
    <div className="score-setup">
      <section>
        <h3>{t("score-sport")}</h3>
        <select aria-label={t("score-sport")} value={view.sport} onChange={(event) => void backend.scoreEdit({ type: "sport", sport: event.target.value as ScoreView["sport"] })}>
          {GROUPS.map((group) => (
            <optgroup key={group} label={t(`score-group-${group}`)}>
              {sports
                .filter(({ scoring }) => scoring === group)
                .map(({ sport }) => (
                  <option key={sport} value={sport}>
                    {t(`sport-${sport}`)}
                  </option>
                ))}
            </optgroup>
          ))}
        </select>
        <p className="muted">{t("score-sport-help")}</p>
      </section>
      <section className="score-teams">
        {SIDES.map((side, index) => (
          <TeamForm key={side} backend={backend} view={view} side={side} index={index as 0 | 1} onError={onError} />
        ))}
      </section>
      {spec && <RulesForm key={view.sport} backend={backend} spec={spec} rules={view.rules} />}
    </div>
  );
}

function TeamForm({ backend, view, side, index, onError }: { backend: ScoreBackend; view: ScoreView; side: ScoreSide; index: 0 | 1; onError: OnError }) {
  const team = view.teams[index];
  const title = t(`score-side-${side}`);
  const edit = (part: { name?: string; code?: string; color?: string }) =>
    void backend.scoreEdit({ type: "team", side, name: null, code: null, color: null, ...part });
  return (
    <fieldset>
      <legend>{title}</legend>
      <label>
        {t("score-team-name")}
        <DraftInput label={`${t("score-team-name")} · ${title}`} maxLength={40} value={team.name} onSave={(name) => edit({ name })} />
      </label>
      <label>
        {t("score-team-code")}
        <DraftInput label={`${t("score-team-code")} · ${title}`} maxLength={6} value={team.code} onSave={(code) => edit({ code })} />
      </label>
      <label>
        {t("score-team-color")}
        <input type="color" aria-label={`${t("score-team-color")} · ${title}`} value={team.color} onChange={(event) => edit({ color: event.target.value })} />
      </label>
      {(team.logo || backend.pickLogo) && (
        <div className="score-logo">
          {team.logo ? <img src={backend.logoUrl(side, team.logo)} alt={t("score-logo", { team: team.name || title })} /> : <span className="muted">{t("score-logo-none")}</span>}
          {backend.pickLogo && (
            <button
              type="button"
              onClick={() =>
                void backend.pickLogo!(side).then((kept) => {
                  if (kept === false) onError(t("score-logo-failed"), t("score-logo-failed-body"));
                })
              }
            >
              {t("score-logo-pick")}
            </button>
          )}
          {team.logo && (
            <button type="button" aria-label={t("score-logo-clear", { team: team.name || title })} onClick={() => void backend.scoreEdit({ type: "clearLogo", side })}>
              <DeleteIcon aria-hidden />
            </button>
          )}
        </div>
      )}
    </fieldset>
  );
}

type NumberRule = { [K in keyof ScoreRules]: ScoreRules[K] extends number ? K : never }[keyof ScoreRules];
type FlagRule = { [K in keyof ScoreRules]: ScoreRules[K] extends boolean ? K : never }[keyof ScoreRules];

/** Luật chỉnh được của từng cách tính. Ô nào môn này không dùng thì không hiện. */
function RulesForm({ backend, spec, rules }: { backend: ScoreBackend; spec: SportSpec; rules: ScoreRules }) {
  // Sửa liền hai ô trước khi lõi trả lời thì lần sau phải tính từ lần trước, không từ bản đang vẽ.
  const latest = useRef(rules);
  const answered = JSON.stringify(rules);
  useEffect(() => void (latest.current = rules), [answered]);
  const change = (part: Partial<ScoreRules>) => {
    latest.current = { ...latest.current, ...part };
    void backend.scoreEdit({ type: "rules", rules: latest.current });
  };
  const own = spec.rules;
  const { scoring } = spec;
  const timed = own.periodSeconds > 0;
  const numbers: [NumberRule, boolean, number, number][] = [
    ["periods", own.periods > 0, 1, 20],
    ["bestOf", own.bestOf > 0, 1, 11],
    ["target", scoring === "sets" || own.target > 0, 0, 999],
    ["finalTarget", scoring === "sets", 1, 99],
    ["winBy", scoring === "sets", 1, 2],
    ["cap", scoring === "sets", 0, 199],
    ["games", scoring === "tennis", 1, 9],
    ["legs", scoring === "darts", 1, 11],
    ["start", scoring === "darts", 101, 1001],
    ["overtimeTarget", timed && scoring !== "rounds", 0, 99],
    ["timeouts", own.timeouts > 0, 0, 9],
    ["foulLimit", own.foulLimit > 0, 0, 20],
  ];
  const flags: [FlagRule, boolean][] = [
    ["countDown", timed],
    ["sideOut", spec.sport === "pickleball"],
    ["doubles", spec.sport === "pickleball"],
    ["doubleOut", scoring === "darts"],
    ["runAhead", spec.sport === "baseball" || spec.sport === "softball"],
  ];
  const same = (one: ScoreRules) => JSON.stringify(one) === answered;
  const presets = [{ id: "default", rules: own }, ...spec.presets];
  return (
    <section>
      <h3>{t("score-rules")}</h3>
      {presets.length > 1 && (
        <div className="score-presets" role="group" aria-label={t("score-presets")}>
          {presets.map(({ id, rules }) => (
            <button key={id} type="button" aria-pressed={same(rules)} onClick={() => change(rules)}>
              {t(id === "default" ? "score-preset-default" : `score-preset-${spec.sport}-${id}`)}
            </button>
          ))}
        </div>
      )}
      <div className="score-rules">
        {timed &&
          (["periodSeconds", "overtimeSeconds"] as const)
            .filter((name) => name === "periodSeconds" || scoring !== "rounds")
            .map((name) => (
              <label key={name}>
                {t(`score-rule-${name}`)}
                <ParsedInput value={rules[name]} format={clockText} parse={parseClockText} placeholder="00:00" onChange={(value) => change({ [name]: value })} />
              </label>
            ))}
        {numbers
          .filter(([, used]) => used)
          .map(([name, , low, high]) => (
            <label key={name}>
              {t(`score-rule-${name}`)}
              <ParsedInput
                value={rules[name]}
                format={String}
                parse={(text) => (/^\d+$/.test(text) && Number(text) >= low && Number(text) <= high ? Number(text) : null)}
                placeholder={String(own[name])}
                onChange={(value) => change({ [name]: value })}
              />
            </label>
          ))}
        {scoring === "tennis" && (
          <>
            <label>
              {t("score-rule-deuce")}
              <select value={rules.deuce} onChange={(event) => change({ deuce: event.target.value as ScoreRules["deuce"] })}>
                {(["advantage", "golden", "star"] as const).map((id) => (
                  <option key={id} value={id}>
                    {t(`score-deuce-${id}`)}
                  </option>
                ))}
              </select>
            </label>
            <label>
              {t("score-rule-finalSet")}
              <select value={rules.finalSet} onChange={(event) => change({ finalSet: event.target.value as ScoreRules["finalSet"] })}>
                {(["same", "longTiebreak", "matchTiebreak", "advantage"] as const).map((id) => (
                  <option key={id} value={id}>
                    {t(`score-final-${id}`)}
                  </option>
                ))}
              </select>
            </label>
          </>
        )}
        {flags
          .filter(([, used]) => used)
          .map(([name]) => (
            <label key={name} className="check">
              <input type="checkbox" checked={rules[name]} onChange={(event) => change({ [name]: event.target.checked })} />
              {t(`score-rule-${name}`)}
            </label>
          ))}
      </div>
      <p className="muted">{t("score-rules-help")}</p>
      {spec.sport === "badminton" && <p className="muted">{t("score-badminton-note")}</p>}
    </section>
  );
}

const FIELDS: [ScoreField, TitleKind][] = [
  ...(["Name", "Code", "Score", "Sets", "Games", "Fouls", "Timeouts", "Penalties", "Serve"] as const).flatMap(
    (part) => [[`home${part}`, "text"], [`away${part}`, "text"]] as [ScoreField, TitleKind][],
  ),
  ["homeLogo", "image"],
  ["awayLogo", "image"],
  ["homeColor", "color"],
  ["awayColor", "color"],
  ["clock", "text"],
  ["period", "text"],
  ["parts", "text"],
  ["status", "text"],
  ["sport", "text"],
];

/** Đưa tỷ số vào title vMix (FR-62). */
export function ScoreTitles({ backend, titles, onError }: { backend: ScoreBackend; titles: TitlesView; onError: OnError }) {
  const run = (action: Promise<void>) => void action.catch((error) => onError(t("score-titles-failed"), scoreError(error)));
  return (
    <div className="score-setup">
      <p className="muted">{t("score-titles-help")}</p>
      {titles.closed && (
        <p className="warn score-note" role="status">
          <WarningIcon aria-hidden />
          {t(titles.closed === "notSent" ? "console-offline" : `outcome-${titles.closed}`)}
        </p>
      )}
      {titles.titles.map(({ target, problem }) => {
        const found = titles.inputs.find(({ input }) => input.key === target.input?.key);
        const name = target.input?.title || t("input-number", { number: target.input?.number ?? 0 });
        return (
          <section key={target.id} className="score-title" aria-label={name}>
            <header>
              <label className="check">
                <input type="checkbox" checked={target.on} onChange={(event) => run(backend.titleEdit({ type: "on", id: target.id, on: event.target.checked }))} />
                <b>{name}</b>
              </label>
              <button type="button" onClick={() => run(backend.titleEdit({ type: "auto", id: target.id }))}>
                {t("score-titles-auto")}
              </button>
              <RemoveButton label={t("score-titles-remove", { name })} onRemove={() => run(backend.titleEdit({ type: "remove", id: target.id }))} />
            </header>
            {problem && (
              <p className="warn score-note" role="alert">
                <WarningIcon aria-hidden />
                {scoreError(problem)}
              </p>
            )}
            <div className="score-map">
              {FIELDS.map(([field, kind]) => (
                <FieldRow
                  key={field}
                  label={t(`score-field-${field}`)}
                  value={target.map[field] ?? ""}
                  kind={kind}
                  title={found}
                  onChange={(name) => run(backend.titleEdit({ type: "map", id: target.id, field, name }))}
                />
              ))}
            </div>
          </section>
        );
      })}
      <div className="score-row">
        <TitlePicker label={t("score-titles-add")} inputs={titles.inputs} onPick={(input) => run(backend.titleEdit({ type: "add", input }))} />
        <button type="button" disabled={titles.titles.length === 0} onClick={() => run(backend.resendTitles())}>
          <RefreshIcon aria-hidden />
          {t("score-titles-resend")}
        </button>
      </div>
      {titles.inputs.length === 0 && <p className="muted">{t("score-titles-none")}</p>}
    </div>
  );
}

const TYPED = "\n";

/** Chọn trường từ danh sách vMix báo. Trường không có trong danh sách thì tự gõ tên. */
export function FieldRow(props: { label: string; value: string; kind: TitleKind; title: TitleInput | undefined; onChange: (name: string) => void }) {
  const { label, value, kind, title } = props;
  const names = title?.fields.filter((field) => field.kind === kind).map(({ name }) => name) ?? [];
  const [typing, setTyping] = useState(false);
  const unknown = value !== "" && !names.includes(value);
  return (
    <label>
      <span>{label}</span>
      {typing || names.length === 0 ? (
        <DraftInput
          label={label}
          maxLength={100}
          value={value}
          onSave={(name) => {
            setTyping(false);
            props.onChange(name);
          }}
        />
      ) : (
        <select aria-label={label} value={value} onChange={(event) => (event.target.value === TYPED ? setTyping(true) : props.onChange(event.target.value))}>
          <option value="">{t("score-field-none")}</option>
          {names.map((name) => (
            <option key={name} value={name}>
              {name}
            </option>
          ))}
          {unknown && <option value={value}>{t("score-field-missing", { name: value })}</option>}
          <option value={TYPED}>{t("score-field-type")}</option>
        </select>
      )}
    </label>
  );
}

export function TitlePicker(props: { label: string; inputs: TitleInput[]; onPick: (input: TitleInput["input"]) => void }) {
  return (
    <span className="score-picker">
      <AddIcon aria-hidden />
      <select
        aria-label={props.label}
        disabled={props.inputs.length === 0}
        value=""
        onChange={(event) => {
          const found = props.inputs.find(({ input }) => input.key === event.target.value);
          if (found) props.onPick(found.input);
        }}
      >
        <option value="" disabled>
          {props.label}
        </option>
        {props.inputs.map(({ input }) => (
          <option key={input.key} value={input.key}>
            {input.number} · {input.title}
          </option>
        ))}
      </select>
    </span>
  );
}

/** Chọn kiểu đồ họa và xem trước (FR-63). `address` là gốc địa chỉ của Web Controller. */
export function ScoreStyles({ backend, view, address }: { backend: ScoreBackend; view: ScoreView; address: string | null }) {
  return (
    <div className="score-setup">
      <Segmented label={t("score-style")} value={view.style} options={STYLES.map((value) => ({ value, label: t(`score-style-${value}`) }))} onChange={(style: ScoreStyle) => void backend.scoreEdit({ type: "style", style })} />
      <Preview>
        <ScoreGraphic view={view} style={view.style} logo={backend.logoUrl} />
      </Preview>
      <OverlayAddress address={address} path="/score/overlay" note={t("score-style-fixed")} />
    </div>
  );
}

export function Preview({ children }: { children: React.ReactNode }) {
  const box = useRef<HTMLDivElement>(null);
  const [shrink, setShrink] = useState(0.3);
  useEffect(() => {
    const watch = new ResizeObserver(([entry]) => setShrink(entry!.contentRect.width / 1920));
    watch.observe(box.current!);
    return () => watch.disconnect();
  }, []);
  return (
    <div ref={box} className="graphic-preview" role="img" aria-label={t("score-preview")} style={{ "--shrink": shrink } as CSSProperties}>
      {children}
    </div>
  );
}

export function OverlayAddress({ address, path, note }: { address: string | null; path: string; note: string }) {
  if (!address) {
    return (
      <p className="warn score-note" role="status">
        <WarningIcon aria-hidden />
        {t("score-overlay-off")}
      </p>
    );
  }
  return (
    <div className="score-address">
      <p>{t("score-overlay-help")}</p>
      <code>{address.replace(/\/$/, "") + path}</code>
      <p className="muted">{note}</p>
    </div>
  );
}
