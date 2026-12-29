import { useState } from "react";
import type { PlanBackend } from "../shared/backend";
import type { CsvColumn } from "../shared/bindings/CsvColumn";
import type { CsvSeparator } from "../shared/bindings/CsvSeparator";
import type { Plan } from "../shared/bindings/Plan";
import type { WebView } from "../shared/bindings/WebView";
import { t } from "../shared/i18n";
import { ExportIcon } from "../shared/icons";
import { useAnyThumb } from "../shared/thumbs";
import { Modal, Tabs } from "../shared/ui";
import { COMPANION_DEFAULT, CompanionExport, companionReady, localAddress, type CompanionChoice } from "./CompanionExport";

const COLUMNS: CsvColumn[] = [
  "position",
  "start",
  "end",
  "length",
  "name",
  "segment",
  "location",
  "media",
  "recording",
  "after",
  "commands",
  "notes",
  "technicalNotes",
];
const SEPARATORS: CsvSeparator[] = ["semicolon", "comma", "tab"];

export function ExportDialog(props: {
  plan: Plan;
  backend: PlanBackend;
  web: WebView | null;
  onDone: (path: string) => void;
  onError: (path: string, error: unknown) => void;
  onClose: () => void;
}) {
  const [format, setFormat] = useState<"html" | "csv" | "companion">("html");
  const [columns, setColumns] = useState<ReadonlySet<CsvColumn>>(new Set(COLUMNS));
  const [separator, setSeparator] = useState<CsvSeparator>("semicolon");
  const [pictures, setPictures] = useState(true);
  const anyPicture = useAnyThumb();
  const [headerBlock, setHeaderBlock] = useState(false);
  const [companion, setCompanion] = useState<CompanionChoice>(COMPANION_DEFAULT);
  const [badPin, setBadPin] = useState(false);

  const submit = async () => {
    const path = await props.backend.pickSave(props.plan.name, format === "companion" ? "companionconfig" : format);
    if (!path) return;
    try {
      if (format === "html") await props.backend.exportHtml(path, pictures);
      else if (format === "companion") {
        const { model, pages, warnSeconds, base, writePin, pin } = companion;
        await props.backend.exportCompanion(path, { model, pages, warnSeconds }, base ?? localAddress(props.web), writePin ? pin : null);
      } else {
        // Thứ tự cột luôn theo timeline, không theo thứ tự bấm chọn.
        const chosen = COLUMNS.filter((column) => columns.has(column));
        await props.backend.exportCsv(path, { columns: chosen, separator, headerBlock });
      }
      props.onDone(path);
    } catch (error) {
      if (error === "badPin") setBadPin(true);
      else props.onError(path, error);
    }
  };

  return (
    <Modal
      wide={format === "companion"}
      title={t("export-title")}
      onClose={props.onClose}
      footer={
        <>
          <button type="button" onClick={props.onClose}>
            {t("action-cancel")}
          </button>
          <button
            type="button"
            className="primary"
            disabled={(format === "csv" && columns.size === 0) || (format === "companion" && !companionReady(companion))}
            onClick={() => void submit()}
          >
            <ExportIcon aria-hidden />
            {t(`export-${format}-submit`)}
          </button>
        </>
      }
    >
      <Tabs
        value={format}
        onChange={setFormat}
        options={[
          { value: "html", label: t("export-html") },
          { value: "csv", label: t("export-csv") },
          { value: "companion", label: t("export-companion") },
        ]}
      />
      {format === "companion" ? (
        <CompanionExport
          backend={props.backend}
          web={props.web}
          choice={companion}
          badPin={badPin}
          onChange={(next) => {
            setBadPin(false);
            setCompanion(next);
          }}
        />
      ) : format === "html" ? (
        <>
          <p>{t("export-html-help")}</p>
          {anyPicture && (
            <label className="check">
              <input type="checkbox" checked={pictures} onChange={(e) => setPictures(e.target.checked)} />
              {t("export-pictures")}
            </label>
          )}
        </>
      ) : (
        <div className="export-csv">
          <p>{t("export-csv-help")}</p>
          <fieldset className="field">
            <legend>{t("export-columns")}</legend>
            <div className="export-columns">
              {COLUMNS.map((column) => (
                <label className="check" key={column}>
                  <input
                    type="checkbox"
                    checked={columns.has(column)}
                    onChange={(e) => {
                      const next = new Set(columns);
                      if (e.target.checked) next.add(column);
                      else next.delete(column);
                      setColumns(next);
                    }}
                  />
                  {(column === "name" && props.plan.info.nameColumn) || t(`plan-col-${column}`)}
                </label>
              ))}
            </div>
          </fieldset>
          <fieldset className="field">
            <legend>{t("export-separator")}</legend>
            <div className="choice">
              {SEPARATORS.map((value) => (
                <label key={value}>
                  <input
                    type="radio"
                    name="separator"
                    checked={separator === value}
                    onChange={() => setSeparator(value)}
                  />
                  {t(`export-separator-${value}`)}
                </label>
              ))}
            </div>
          </fieldset>
          <label className="check">
            <input type="checkbox" checked={headerBlock} onChange={(e) => setHeaderBlock(e.target.checked)} />
            {t("export-headerBlock")}
          </label>
        </div>
      )}
    </Modal>
  );
}
