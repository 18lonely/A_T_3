import { useState, type ReactNode } from "react";
import type { ScoreFinish } from "./bindings/ScoreFinish";
import type { ScoreOrder } from "./bindings/ScoreOrder";
import type { ScoreSide } from "./bindings/ScoreSide";
import type { ScoreView } from "./bindings/ScoreView";
import { t } from "./i18n";
import { DoneIcon, NextCueIcon, NewPlanIcon, PauseIcon, PlayIcon, RestartIcon, ScoreIcon, UndoIcon } from "./icons";
import { clockText, inkOn, parseClockText, scoreError, SIDES, subScores, useClock, type ScoreBackend } from "./score";
import { useTwoStep } from "./ui";

interface Props {
  backend: ScoreBackend;
  view: ScoreView;
  onError: (title: string, body: string) => void;
}
type Send = (order: ScoreOrder) => void;

/**
 * Bàn tỷ số (T08): bấm điểm, đồng hồ, lỗi, hiệp. Mỗi lần bấm gửi "cộng thêm" chứ không gửi con số
 * đang hiện, nên bấm nhanh hơn lúc vẽ lại, hay hai máy cùng bấm, đều được tính đủ.
 */
export function ScoreDesk({ backend, view, onError }: Props) {
  const send: Send = (order) =>
    void backend.scoreOrder(order).catch((error) => onError(t("score-order-failed"), scoreError(error)));
  const { game, scoring } = view;
  const over = game.over !== null;
  const locked = over || game.between;
  const innings = view.sport === "baseball" || view.sport === "softball";
  return (
    <div className="score-desk" data-scoring={scoring}>
      <div className="score-board">
        {SIDES.map((side, index) => (
          <TeamPanel key={side} view={view} side={side} index={index as 0 | 1} />
        ))}
        <div className="score-now" role="status">
          <b>{view.period || t(`sport-${view.sport}`)}</b>
          {view.status && <span>{view.status}</span>}
          {innings && (
            <span>
              Ball {game.count.balls} · Strike {game.count.strikes} · Out {game.count.outs}
            </span>
          )}
        </div>
      </div>

      {view.clock && <ClockPanel view={view} send={send} />}

      {game.between && !over && (
        <button type="button" className="primary score-continue" onClick={() => send({ cmd: "next" })}>
          <NextCueIcon aria-hidden />
          {t(nextLabel(view))}
        </button>
      )}

      {scoring === "darts" ? (
        <DartsPad view={view} disabled={locked} send={send} />
      ) : scoring === "rounds" ? (
        <CardsPad view={view} disabled={locked} send={send} />
      ) : (
        <Pair>{(side) => <PointButtons view={view} side={side} disabled={locked} send={send} />}</Pair>
      )}

      {innings && (
        <div className="score-row">
          {(["ball", "strike", "out"] as const).map((cmd) => (
            <button key={cmd} type="button" disabled={over} onClick={() => send({ cmd })}>
              {cmd[0]!.toUpperCase() + cmd.slice(1)}
            </button>
          ))}
        </div>
      )}

      <Pair>{(side) => <Counters view={view} side={side} disabled={over} send={send} />}</Pair>

      <div className="score-row score-actions">
        <button type="button" disabled={view.undo === null} onClick={() => send({ cmd: "undo" })}>
          <UndoIcon aria-hidden />
          {t("score-undo")}
          {view.undo && <small>{undoText(view, view.undo)}</small>}
        </button>
        {(scoring === "goals" || scoring === "points") && view.rules.periods > 0 && (
          <Guarded disabled={over} icon={<NextCueIcon aria-hidden />} label={t(nextLabel(view))} onPress={() => send({ cmd: "next" })} />
        )}
        <Guarded disabled={over} icon={<ScoreIcon aria-hidden />} label={t("score-finish")} onPress={() => send({ cmd: "finish", winner: null, by: "score" })} />
        <Guarded icon={<NewPlanIcon aria-hidden />} label={t("score-new")} onPress={() => send({ cmd: "new" })} />
      </div>
    </div>
  );
}

const nextLabel = ({ sport, scoring, game, rules }: ScoreView) => {
  if (scoring === "darts") return game.games.some((legs) => legs > rules.legs / 2) ? "score-next-set" : "score-next-leg";
  if (scoring === "rounds") return "score-next-round";
  if (scoring === "tennis" || sport === "volleyball" || sport === "beachVolleyball") return "score-next-set";
  if (scoring === "sets") return "score-next-game";
  return sport === "baseball" || sport === "softball" ? "score-next-half-inning" : "score-next-period";
};

const teamCode = (view: ScoreView, side: ScoreSide) => {
  const team = view.teams[SIDES.indexOf(side)]!;
  return team.code || team.name;
};

/** Nói rõ sắp hoàn tác cái gì, để không lùi nhầm. */
function undoText(view: ScoreView, order: ScoreOrder): string {
  const signed = (value: number) => (value > 0 ? `+${value}` : String(value));
  switch (order.cmd) {
    case "add":
      return `${teamCode(view, order.side)} ${signed(order.value)}`;
    case "set":
    case "throw":
      return `${teamCode(view, order.side)} ${order.value}`;
    case "bust":
      return `${t("score-bust")} ${teamCode(view, order.side)}`;
    case "foul":
      return `${t("score-log-foul")} ${teamCode(view, order.side)}`;
    case "timeout":
      return `${t("score-timeouts")} ${teamCode(view, order.side)}`;
    case "penalty":
      return `${t("score-penalties")} ${teamCode(view, order.side)}`;
    case "serve":
      return t("score-serving");
    case "cards":
      return `${order.home}–${order.away}`;
    case "clock":
    case "clockSet":
      return t("score-clock");
    case "next":
      return t("score-undo-next");
    case "finish":
      return t("score-finish");
    case "new":
      return t("score-new");
    default:
      return order.cmd[0]!.toUpperCase() + order.cmd.slice(1);
  }
}

function Pair({ children }: { children: (side: ScoreSide) => ReactNode }) {
  return (
    <div className="score-pair">
      {SIDES.map((side) => (
        <div key={side}>{children(side)}</div>
      ))}
    </div>
  );
}

function Guarded(props: { label: string; icon: ReactNode; disabled?: boolean; onPress: () => void }) {
  const { armed, press } = useTwoStep(props.onPress);
  return (
    <button type="button" className={armed ? "armed" : undefined} disabled={props.disabled} onClick={press}>
      {props.icon}
      {armed ? t("switch-again") : props.label}
    </button>
  );
}

function TeamPanel({ view, side, index }: { view: ScoreView; side: ScoreSide; index: 0 | 1 }) {
  const team = view.teams[index];
  const { game } = view;
  const wins = game.over?.winner === side;
  return (
    <section className="score-team" data-side={side} aria-label={team.name || t(`score-side-${side}`)} style={{ "--team": team.color, "--ink": inkOn(team.color) } as React.CSSProperties}>
      <h3>
        {game.serving === side && !game.over && <i title={t("score-serving")} role="img" aria-label={t("score-serving")} />}
        <span>{team.name || team.code || t(`score-side-${side}`)}</span>
        {wins && <ScoreIcon aria-hidden />}
      </h3>
      <strong>{view.points[index]}</strong>
      <small>
        {subScores(view)
          .map(({ id, values }) => `${t(`score-${id}`)} ${values[index]}`)
          .join(" · ")}
        {game.penalties[0] + game.penalties[1] > 0 && ` ${t("score-penalties")} ${game.penalties[index]}`}
        {view.sport === "pickleball" && view.rules.doubles && view.rules.sideOut && game.serving === side && ` · ${t("score-server", { number: game.serverNumber })}`}
      </small>
    </section>
  );
}

function ClockPanel({ view, send }: { view: ScoreView; send: Send }) {
  const clock = view.clock!;
  const seconds = useClock(clock);
  const [editing, setEditing] = useState<string | null>(null);
  const typed = editing === null ? null : parseClockText(editing);
  const adjust = [-60, -1, 1, 60];
  return (
    <section className="score-clock" aria-label={t("score-clock")}>
      {editing === null ? (
        <button type="button" className="score-time" title={t("score-clock-edit")} aria-label={`${t("score-clock-edit")}: ${clockText(seconds)}`} onClick={() => setEditing(clockText(seconds))}>
          {clockText(seconds)}
        </button>
      ) : (
        <form
          onSubmit={(event) => {
            event.preventDefault();
            if (typed === null) return;
            send({ cmd: "clockSet", ms: typed * 1000 });
            setEditing(null);
          }}
        >
          <input autoFocus inputMode="text" aria-label={t("score-clock-value")} aria-invalid={typed === null} value={editing} onFocus={(event) => event.target.select()} onChange={(event) => setEditing(event.target.value)} />
          <button className="primary" disabled={typed === null}>
            {t("score-clock-apply")}
          </button>
          <button type="button" onClick={() => setEditing(null)}>
            {t("action-cancel")}
          </button>
        </form>
      )}
      <div className="score-row">
        {/* Gửi rõ chạy hay dừng, để hai người cùng bấm không làm ngược lại nhau. */}
        <button type="button" className="score-run" aria-pressed={clock.running} onClick={() => send({ cmd: "clock", order: clock.running ? "stop" : "start" })}>
          {clock.running ? <PauseIcon aria-hidden /> : <PlayIcon aria-hidden />}
          {t(clock.running ? "score-clock-stop" : "score-clock-start")}
        </button>
        {adjust.map((by) => (
          <button key={by} type="button" className="score-step" aria-label={t(`score-clock-${by > 0 ? "plus" : "minus"}-${Math.abs(by)}`)} onClick={() => send({ cmd: "clockAdjust", ms: by * 1000 })}>
            {by > 0 ? "+" : "−"}
            {Math.abs(by) === 60 ? "1′" : "1″"}
          </button>
        ))}
        <Guarded icon={<RestartIcon aria-hidden />} label={t("score-clock-reset")} onPress={() => send({ cmd: "clock", order: "reset" })} />
      </div>
    </section>
  );
}

function PointButtons({ view, side, disabled, send }: { view: ScoreView; side: ScoreSide; disabled: boolean; send: Send }) {
  const index = SIDES.indexOf(side) as 0 | 1;
  const name = teamCode(view, side);
  // Pickleball: bên đỡ thắng pha bóng thì không có điểm, chỉ lấy được lượt giao.
  const rally = view.rules.sideOut;
  return (
    <div className="score-points" style={{ "--team": view.teams[index].color, "--ink": inkOn(view.teams[index].color) } as React.CSSProperties}>
      {view.values.map((value) => (
        <button key={value} type="button" className="score-plus" disabled={disabled} aria-label={t(rally ? "score-rally" : "score-add", { value, team: name })} onClick={() => send({ cmd: "add", side, value })}>
          +{value}
          {view.scoring === "points" && <small>{t(`score-value-${view.sport}-${value}`)}</small>}
          {rally && <small>{t("score-rally-short")}</small>}
        </button>
      ))}
      <button type="button" className="score-minus" disabled={disabled || view.game.score[index] === 0} aria-label={t("score-subtract", { team: name })} onClick={() => send({ cmd: "add", side, value: -1 })}>
        −1
      </button>
    </div>
  );
}

/** Lỗi, hội ý, luân lưu, bên giao bóng. Chỉ hiện những gì môn này có. */
function Counters({ view, side, disabled, send }: { view: ScoreView; side: ScoreSide; disabled: boolean; send: Send }) {
  const index = SIDES.indexOf(side) as 0 | 1;
  const { game, fouls, rules, shootout } = view;
  const name = teamCode(view, side);
  const tied = game.score[0] === game.score[1];
  const kicks = game.penalties[0] + game.penalties[1] > 0;
  const lastPeriod = game.period >= rules.periods;
  const rows = [
    fouls !== "none" && { cmd: "foul" as const, label: t(`score-fouls-${fouls}`), value: String(game.fouls[index]), warn: view.inPenalty[index], count: game.fouls[index], most: 99 },
    rules.timeouts > 0 && { cmd: "timeout" as const, label: t("score-timeouts"), value: `${game.timeouts[index]}/${view.timeoutsAllowed}`, warn: false, count: game.timeouts[index], most: view.timeoutsAllowed },
    shootout && ((tied && lastPeriod) || kicks) && { cmd: "penalty" as const, label: t("score-penalties"), value: String(game.penalties[index]), warn: false, count: game.penalties[index], most: 99 },
  ].filter((row) => row !== false);
  const serves = (view.scoring === "sets" || view.scoring === "tennis" || view.scoring === "darts") && !game.between;
  if (rows.length === 0 && !serves) return null;
  return (
    <div className="score-counters">
      {rows.map(({ cmd, label, value, warn, count, most }) => (
        <div key={cmd} role="group" aria-label={`${label} ${name}`}>
          <span>
            {label} <b>{value}</b>
            {warn && <em className="warn">{t("score-in-penalty")}</em>}
          </span>
          <button type="button" aria-label={t("score-count-less", { label, team: name })} disabled={disabled || count === 0} onClick={() => send({ cmd, side, value: -1 })}>
            −
          </button>
          <button type="button" aria-label={t("score-count-more", { label, team: name })} disabled={disabled || count >= most} onClick={() => send({ cmd, side, value: 1 })}>
            +
          </button>
        </div>
      ))}
      {serves && (
        <button type="button" aria-pressed={game.serving === side} disabled={disabled} onClick={() => send({ cmd: "serve", side })}>
          {game.serving === side && <DoneIcon aria-hidden />}
          {t(view.scoring === "darts" ? (game.serving === side ? "score-throwing" : "score-to-throw") : game.serving === side ? "score-serving" : "score-to-serve")}
        </button>
      )}
    </div>
  );
}

const COMMON_THROWS = [26, 41, 45, 60, 81, 85, 100, 140, 180];

function DartsPad({ view, disabled, send }: { view: ScoreView; disabled: boolean; send: Send }) {
  const [text, setText] = useState("");
  const side = view.game.serving ?? "home";
  const value = /^\d{1,3}$/.test(text) && Number(text) <= 180 ? Number(text) : null;
  const go = (points: number) => {
    send({ cmd: "throw", side, value: points });
    setText("");
  };
  return (
    <section className="score-darts" aria-label={t("score-throwing")}>
      <p>
        {t("score-darts-turn", { team: teamCode(view, side) })}
        {view.game.last.some((last) => last !== null) && <small>{t("score-darts-last", { home: view.game.last[0] ?? "–", away: view.game.last[1] ?? "–" })}</small>}
      </p>
      <div className="score-throws">
        {COMMON_THROWS.map((points) => (
          <button key={points} type="button" disabled={disabled} onClick={() => go(points)}>
            {points}
          </button>
        ))}
      </div>
      <form
        className="score-row"
        onSubmit={(event) => {
          event.preventDefault();
          if (value !== null && !disabled) go(value);
        }}
      >
        <input inputMode="numeric" aria-label={t("score-darts-points")} placeholder={t("score-darts-points")} aria-invalid={text !== "" && value === null} value={text} onChange={(event) => setText(event.target.value.replace(/\D/g, "").slice(0, 3))} />
        <button className="primary" disabled={disabled || value === null}>
          {t("score-darts-enter")}
        </button>
        <button type="button" disabled={disabled} onClick={() => send({ cmd: "bust", side })}>
          {t("score-bust")}
        </button>
      </form>
    </section>
  );
}

const CARDS: [number, number][] = [[10, 9], [9, 10], [10, 8], [8, 10], [10, 10], [10, 7], [7, 10], [9, 9]];
const EARLY: ScoreFinish[] = ["knockout", "technicalKnockout", "submission", "disqualified", "walkover"];

function CardsPad({ view, disabled, send }: { view: ScoreView; disabled: boolean; send: Send }) {
  const [by, setBy] = useState<ScoreFinish>("knockout");
  const over = view.game.over !== null;
  const ways = EARLY.filter((way) => way !== "submission" || view.sport === "mma");
  return (
    <>
      <section className="score-cards" aria-label={t("score-cards")}>
        <p>{t("score-cards-help", { home: teamCode(view, "home"), away: teamCode(view, "away") })}</p>
        <div className="score-throws">
          {CARDS.map(([home, away]) => (
            <button key={`${home}-${away}`} type="button" disabled={disabled} onClick={() => send({ cmd: "cards", home, away })}>
              {home}–{away}
            </button>
          ))}
        </div>
      </section>
      <div className="score-row score-early">
        <select aria-label={t("score-early")} value={by} disabled={over} onChange={(event) => setBy(event.target.value as ScoreFinish)}>
          {ways.map((way) => (
            <option key={way} value={way}>
              {t(`score-by-${way}`)}
            </option>
          ))}
        </select>
        {SIDES.map((side) => (
          <Guarded key={side} disabled={over} icon={null} label={t("score-early-winner", { team: teamCode(view, side) })} onPress={() => send({ cmd: "finish", winner: side, by })} />
        ))}
      </div>
    </>
  );
}
