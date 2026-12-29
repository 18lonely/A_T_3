import type { ReactNode } from "react";
import type { ScoreSide } from "./bindings/ScoreSide";
import type { ScoreStyle } from "./bindings/ScoreStyle";
import type { ScoreView } from "./bindings/ScoreView";
import { t } from "./i18n";
import { bySets, clockText, inkOn, mainScore, SIDES, subScores, tableColumns, useClock } from "./score";

export const STYLES: ScoreStyle[] = ["bar", "broadcast", "minimal", "table"];

/**
 * Đồ họa tỷ số trên khung 1920×1080, nền trong (FR-63). Cùng một thành phần cho trang mở trong vMix
 * và khung xem trước trong app. Màu lấy theo màu đội, không dùng đỏ và xanh lá của tally.
 */
export function ScoreGraphic({ view, style, logo }: { view: ScoreView; style: ScoreStyle; logo: (side: ScoreSide, id: string) => string }) {
  const seconds = useClock(view.clock);
  const clock = view.clock && clockText(seconds);
  const Style = { bar: Bar, broadcast: Broadcast, minimal: Minimal, table: Table }[style];
  return (
    <div className="graphic" data-style={style}>
      <Style view={view} clock={clock} logo={logo} />
    </div>
  );
}

interface Props {
  view: ScoreView;
  clock: string | null;
  logo: (side: ScoreSide, id: string) => string;
}

function Team({ view, index, children }: { view: ScoreView; index: 0 | 1; children: ReactNode }) {
  const team = view.teams[index];
  return (
    <div className="g-team" data-side={SIDES[index]} style={{ "--team": team.color, "--ink": inkOn(team.color) } as React.CSSProperties}>
      {children}
    </div>
  );
}

function Logo({ view, index, logo }: { view: ScoreView; index: 0 | 1; logo: Props["logo"] }) {
  const id = view.teams[index].logo;
  return id ? <img className="g-logo" src={logo(SIDES[index], id)} alt="" /> : null;
}

const code = (view: ScoreView, index: 0 | 1) => view.teams[index].code || view.teams[index].name;
const name = (view: ScoreView, index: 0 | 1) => view.teams[index].name || view.teams[index].code;

/** Bên đang giao bóng hoặc đang ném. */
const Serve = ({ view, index }: { view: ScoreView; index: 0 | 1 }) =>
  view.game.serving === null || view.game.over ? null : <i className="g-serve" data-on={view.game.serving === SIDES[index]} />;

/** Điểm nhỏ rồi điểm lớn của một đội. */
function Points({ view, index }: { view: ScoreView; index: 0 | 1 }) {
  return (
    <>
      {subScores(view).map(({ id, values }) => (
        <span key={id} className="g-sub">
          {values[index]}
        </span>
      ))}
      <b className="g-score">{view.points[index]}</b>
    </>
  );
}

const penalties = ({ game }: ScoreView) => (game.penalties[0] + game.penalties[1] > 0 ? game.penalties : null);

function Status({ view }: { view: ScoreView }) {
  const kicks = penalties(view);
  const text = [view.status, kicks && `${t("score-penalties")} ${kicks[0]}–${kicks[1]}`].filter(Boolean).join(" · ");
  return text ? <div className="g-status">{text}</div> : null;
}

function Count({ view }: { view: ScoreView }) {
  if (view.sport !== "baseball" && view.sport !== "softball") return null;
  const { balls, strikes, outs } = view.game.count;
  return (
    <span className="g-count">
      B {balls} · S {strikes} · O {outs}
    </span>
  );
}

/** Dải ngang ở mép trên, giữa khung hình. */
function Bar({ view, clock, logo }: Props) {
  return (
    <div className="g-bar">
      <Team view={view} index={0}>
        <Logo view={view} index={0} logo={logo} />
        <span className="g-name">{code(view, 0)}</span>
        <Serve view={view} index={0} />
        <Points view={view} index={0} />
      </Team>
      <div className="g-middle">
        {clock && <time>{clock}</time>}
        <span>{view.period}</span>
        <Count view={view} />
      </div>
      <Team view={view} index={1}>
        <Points view={view} index={1} />
        <Serve view={view} index={1} />
        <span className="g-name">{code(view, 1)}</span>
        <Logo view={view} index={1} logo={logo} />
      </Team>
      <Status view={view} />
    </div>
  );
}

/** Bảng lớn ở phần dưới khung hình, đủ tên đội và các set đã đấu. */
function Broadcast({ view, clock, logo }: Props) {
  const parts = bySets(view) ? tableColumns(view).filter((column) => !column.live) : [];
  return (
    <div className="g-broadcast">
      <Team view={view} index={0}>
        <Logo view={view} index={0} logo={logo} />
        <span className="g-name">{name(view, 0)}</span>
        <Serve view={view} index={0} />
        <Points view={view} index={0} />
      </Team>
      <Team view={view} index={1}>
        <Points view={view} index={1} />
        <Serve view={view} index={1} />
        <span className="g-name">{name(view, 1)}</span>
        <Logo view={view} index={1} logo={logo} />
      </Team>
      <div className="g-middle">
        <span>{view.period}</span>
        {clock && <time>{clock}</time>}
        <Count view={view} />
        {parts.length > 0 && <span className="g-parts">{parts.map(({ values }) => values.join("–")).join("   ")}</span>}
        {view.status && <strong>{view.status}</strong>}
      </div>
    </div>
  );
}

/** Hai dòng nhỏ ở góc trên bên trái. */
function Minimal({ view, clock }: Props) {
  return (
    <div className="g-minimal">
      {([0, 1] as const).map((index) => (
        <Team key={index} view={view} index={index}>
          <span className="g-name">{code(view, index)}</span>
          <Serve view={view} index={index} />
          <Points view={view} index={index} />
        </Team>
      ))}
      <div className="g-middle">
        <span>{view.period}</span>
        {clock && <time>{clock}</time>}
        <Count view={view} />
      </div>
      <Status view={view} />
    </div>
  );
}

/** Bảng chi tiết giữa khung hình, cho giờ nghỉ. */
function Table({ view, clock, logo }: Props) {
  const columns = tableColumns(view);
  const total = mainScore(view);
  return (
    <div className="g-table">
      <header>
        <span>{t(`sport-${view.sport}`)}</span>
        <span>{[view.status || view.period, clock].filter(Boolean).join(" · ")}</span>
      </header>
      <table>
        <thead>
          <tr>
            <th />
            {columns.map(({ label, live }) => (
              <th key={label} data-live={live}>
                {label}
              </th>
            ))}
            <th className="g-total">{t(bySets(view) ? "score-sets" : "score-total")}</th>
          </tr>
        </thead>
        <tbody>
          {([0, 1] as const).map((index) => (
            <tr key={index}>
              <th scope="row">
                <Team view={view} index={index}>
                  <Logo view={view} index={index} logo={logo} />
                  <span className="g-name">{name(view, index)}</span>
                  <Serve view={view} index={index} />
                </Team>
              </th>
              {columns.map(({ label, values, live }) => (
                <td key={label} data-live={live}>
                  {values[index]}
                </td>
              ))}
              <td className="g-total">{total[index]}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
