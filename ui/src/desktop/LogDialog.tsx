import { useEffect, useMemo, useRef, useState } from "react";
import type { PlanBackend } from "../shared/backend";
import type { AirRow } from "../shared/bindings/AirRow";
import type { FileError } from "../shared/bindings/FileError";
import type { LogRow } from "../shared/bindings/LogRow";
import { baseName, duration, today, viDate } from "../shared/format";
import { t } from "../shared/i18n";
import { ExportIcon, OpenIcon, SearchIcon, WarningIcon } from "../shared/icons";
import {
  airText,
  isProblem,
  logLabel,
  logOutcome,
  logSource,
  logText,
  matches,
  slotLabel,
  stampClock,
  stampTime,
} from "../shared/log";
import { Modal, Tabs, useStored } from "../shared/ui";

type Kind = "commands" | "air";
const LIMITS = ["100", "200", "500", "1000", "all"] as const;
type Limit = (typeof LIMITS)[number];
const EVERY = 2000;

/** Chữ để lọc được tính một lần cho mỗi dòng, vì một ngày có thể có hàng chục nghìn dòng. */
interface Line<T> {
  row: T;
  text: string;
}
const lines = <T,>(rows: T[], text: (row: T) => string): Line<T>[] => rows.map((row) => ({ row, text: text(row) }));

interface Content {
  day: string;
  commands: Line<LogRow>[];
  next: number;
  cut: boolean;
  air: Line<AirRow>[];
}
const nothing = (day: string): Content => ({ day, commands: [], next: 0, cut: false, air: [] });

/** Màn hình nhật ký (S17, FR-80 đến FR-82). */
export function LogDialog({ backend, onClose }: { backend: PlanBackend; onClose: () => void }) {
  const [kind, setKind] = useStored<Kind>("log-kind", "commands");
  const [limit, setLimit] = useStored<Limit>("log-limit", "200");
  const [live, setLive] = useStored<"on" | "off">("log-refresh", "on");
  const [folder, setFolder] = useState("");
  const [days, setDays] = useState<string[] | null>(null);
  const [day, setDay] = useState<string | null>(null);
  const [content, setContent] = useState(nothing(""));
  const [failed, setFailed] = useState(false);
  const [query, setQuery] = useState("");
  const [problems, setProblems] = useState(false);
  const [message, setMessage] = useState<{ text: string; open?: boolean } | null>(null);

  // Đọc lần lượt, để hai lần làm mới không trả lời ngược thứ tự và chèn trùng dòng.
  const latest = useRef(content);
  latest.current = content;
  useEffect(() => {
    let active = true;
    let timer = 0;
    const read = async () => {
      const [folder, days] = await backend.logDays();
      if (!active) return;
      setFolder(folder);
      setDays((old) => (JSON.stringify(old) === JSON.stringify(days) ? old : days));
      const shown = day ?? days[0];
      if (shown) {
        try {
          const old = latest.current.day === shown ? latest.current : nothing(shown);
          const page = await backend.logCommands(shown, old.next);
          const air = kind === "air" ? lines(await backend.logAir(shown), airText) : old.air;
          if (!active) return;
          const next = {
            day: shown,
            commands: page.rows.length ? [...old.commands, ...lines(page.rows, logText)] : old.commands,
            next: page.next,
            cut: old.cut || page.cut,
            air,
          };
          latest.current = next;
          setContent(next);
          setFailed(false);
        } catch {
          if (active) setFailed(true);
        }
      }
      if (active && live === "on") timer = window.setTimeout(() => void read(), EVERY);
    };
    void read();
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [backend, day, kind, live]);

  const shownDay = day ?? days?.[0] ?? "";
  const all: Line<LogRow | AirRow>[] = kind === "air" ? content.air : content.commands;
  const found = useMemo(() => {
    const wanted = kind === "commands" && problems ? content.commands.filter((line) => isProblem(line.row)) : all;
    return query.trim() ? wanted.filter((line) => matches(line.text, query)) : wanted;
  }, [all, content.commands, kind, problems, query]);
  const rows = useMemo(() => {
    const count = limit === "all" ? found.length : Number(limit);
    return found.slice(-count).reverse();
  }, [found, limit]);

  const save = async () => {
    const path = await backend.pickSave(t(`log-export-name-${kind}`, { day: shownDay }), "csv");
    if (!path) return;
    const file = baseName(path);
    try {
      await backend.exportLog(shownDay, kind === "air", path);
      setMessage({ text: t("export-done", { file }), open: true });
    } catch (error) {
      setMessage({ text: `${t("file-save-failed", { file })}. ${t(`file-${(error as FileError).code ?? "other"}`)}` });
    }
  };
  const openFolder = () =>
    void backend.openLogFolder().then(
      () => setMessage(null),
      () => setMessage({ text: t("log-open-folder-failed") }),
    );

  return (
    <Modal
      wide
      title={t("log-title")}
      onClose={onClose}
      footer={
        <>
          <div className="log-place">
            <span title={folder}>
              {t("log-place")}: <b>{folder}</b>
            </span>
            <small>{t("log-keep")}</small>
          </div>
          <button type="button" onClick={openFolder}>
            <OpenIcon aria-hidden />
            {t("log-open-folder")}
          </button>
          <button type="button" className="primary" disabled={all.length === 0} onClick={() => void save()}>
            <ExportIcon aria-hidden />
            {t("log-export")}
          </button>
        </>
      }
    >
      <div className="log">
        <Tabs
          value={kind}
          onChange={setKind}
          options={[
            { value: "commands", label: t("log-commands") },
            { value: "air", label: t("log-air") },
          ]}
        />
        <div className="log-tools">
          <select aria-label={t("log-day")} disabled={!days?.length} value={shownDay} onChange={(e) => setDay(e.target.value)}>
            {days?.map((value) => (
              <option key={value} value={value}>
                {value === today() ? t("log-day-today", { day: viDate(value) }) : viDate(value)}
              </option>
            ))}
          </select>
          <div className="search">
            <SearchIcon aria-hidden />
            <input
              aria-label={t("log-filter")}
              placeholder={t("log-filter")}
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key !== "Escape" || !query) return;
                e.preventDefault();
                setQuery("");
              }}
            />
          </div>
          <select aria-label={t("log-limit")} title={t("log-limit")} value={limit} onChange={(e) => setLimit(e.target.value as Limit)}>
            {LIMITS.map((value) => (
              <option key={value} value={value}>
                {value === "all" ? t("log-limit-all") : value}
              </option>
            ))}
          </select>
          {kind === "commands" && (
            <label className="check">
              <input type="checkbox" checked={problems} onChange={(e) => setProblems(e.target.checked)} />
              {t("log-problems")}
            </label>
          )}
          <label className="check">
            <input type="checkbox" checked={live === "on"} onChange={(e) => setLive(e.target.checked ? "on" : "off")} />
            {t("log-refresh")}
          </label>
        </div>
        {message && (
          <p className="log-message" role="status">
            {message.text}
            {message.open && (
              <button type="button" onClick={() => void backend.openExported()}>
                {t("export-open")}
              </button>
            )}
          </p>
        )}
        {failed && (
          <p className="warn" role="alert">
            {t("log-read-failed", { day: viDate(shownDay) })}
          </p>
        )}
        <div className="log-rows">
          {days?.length === 0 ? (
            <div className="empty">
              <strong>{t("log-none")}</strong>
              <p>{t("log-none-help")}</p>
            </div>
          ) : rows.length === 0 ? (
            days && <div className="empty">{t(all.length ? "log-no-match" : `log-empty-${kind}`)}</div>
          ) : kind === "air" ? (
            <AirTable rows={rows as Line<AirRow>[]} day={shownDay} />
          ) : (
            <CommandTable rows={rows as Line<LogRow>[]} day={shownDay} />
          )}
        </div>
        <p className="muted log-count">
          {t("log-shown", { shown: rows.length, total: all.length })}{" "}
          {kind === "air" ? t("log-air-help") : content.cut && t("log-cut")}
        </p>
      </div>
    </Modal>
  );
}

const Head = ({ ids }: { ids: string[] }) => (
  <thead>
    <tr>
      {ids.map((id) => (
        <th key={id} data-col={id} scope="col">
          {t(`log-col-${id}`)}
        </th>
      ))}
    </tr>
  </thead>
);

function CommandTable({ rows, day }: { rows: Line<LogRow>[]; day: string }) {
  return (
    <table className="log-commands">
      <Head ids={["time", "source", "what", "result", "request", "took"]} />
      <tbody>
        {rows.map(({ row }, index) => (
          <tr key={rows.length - index} data-event={row.event} data-problem={isProblem(row)}>
            <td>{stampClock(row.at, day, true)}</td>
            <td className="muted">{logSource(row)}</td>
            <td title={logLabel(row)}>{logLabel(row)}</td>
            <td title={row.event === "command" ? row.detail : undefined}>
              {isProblem(row) && <WarningIcon aria-hidden />}
              {logOutcome(row)}
            </td>
            <td className="muted" title={row.event === "command" ? row.request : undefined}>
              {row.event === "command" && row.request}
            </td>
            <td className="muted">{row.event === "command" && row.took_ms}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function AirTable({ rows, day }: { rows: Line<AirRow>[]; day: string }) {
  return (
    <table className="log-air">
      <Head ids={["from", "to", "length", "slot", "input"]} />
      <tbody>
        {rows.map(({ row }) => (
          <tr key={`${row.slot} ${row.from}`} data-end={row.end}>
            <td>{stampClock(row.from, day)}</td>
            <td title={row.end === "ended" ? undefined : t(`log-end-${row.end}`)}>
              {row.end === "onAir" ? (
                <span className="tag" data-tally="program">
                  {t("log-end-onAir")}
                </span>
              ) : (
                <>
                  {row.end !== "ended" && (
                    <WarningIcon role="img" aria-label={t(`log-end-${row.end}`)} aria-hidden={false} />
                  )}
                  {row.to && stampClock(row.to, day)}
                </>
              )}
            </td>
            <td>{airLength(row)}</td>
            <td>{slotLabel(row.slot)}</td>
            <td title={row.item || row.title}>
              {row.number > 0 && <span className="muted">{row.number}. </span>}
              {row.title}
              {row.item && <small>{row.item}</small>}
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

/** Đang lên sóng thì tính tới lúc này, cập nhật theo mỗi lần làm mới. */
function airLength(row: AirRow): string {
  const ms = row.ms ?? (row.end === "onAir" ? Math.max(0, Date.now() - stampTime(row.from)) : null);
  return ms === null ? "" : duration(ms);
}
