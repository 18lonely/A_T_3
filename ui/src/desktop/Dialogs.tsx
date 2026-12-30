import { useState } from "react";
import type { ImportReport } from "../shared/bindings/ImportReport";
import { t } from "../shared/i18n";
import { DoneIcon, WarningIcon } from "../shared/icons";
import { Field, Modal } from "../shared/ui";

export function CreateDialog({ onCreate, onClose }: { onCreate: (name: string) => void; onClose: () => void }) {
  const [name, setName] = useState("");
  return (
    <Modal title={t("create-title")} onClose={onClose}>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          if (name.trim()) onCreate(name);
        }}
      >
        <Field label={t("create-name")}>
          <input
            data-focus
            maxLength={200}
            placeholder={t("create-name-example")}
            value={name}
            onChange={(e) => setName(e.target.value)}
          />
        </Field>
        <div className="dialog-actions">
          <button type="button" onClick={onClose}>
            {t("action-cancel")}
          </button>
          <button className="primary" disabled={!name.trim()}>
            {t("create-submit")}
          </button>
        </div>
      </form>
    </Modal>
  );
}

export function UnsavedDialog(props: {
  name: string;
  onSave: () => void;
  onDiscard: () => void;
  onClose: () => void;
}) {
  return (
    <Modal title={t("unsaved-title", { name: props.name })} onClose={props.onClose}>
      <p>{t("unsaved-body")}</p>
      <div className="dialog-actions">
        <button type="button" onClick={props.onClose}>
          {t("action-cancel")}
        </button>
        <button type="button" onClick={props.onDiscard}>
          {t("unsaved-discard")}
        </button>
        <button type="button" className="primary" data-focus onClick={props.onSave}>
          {t("unsaved-save")}
        </button>
      </div>
    </Modal>
  );
}

export function ImportDialog(props: { file: string; report: ImportReport; onClose: () => void }) {
  const { report } = props;
  return (
    <Modal title={t("import-title", { file: props.file })} onClose={props.onClose}>
      <p>{t("import-summary", { cues: report.cues, items: report.items })}</p>
      {report.notes.length === 0 ? (
        <p className="import-clean">
          <DoneIcon aria-hidden />
          {t("import-clean")}
        </p>
      ) : (
        <ImportNotes report={report} />
      )}
      <div className="dialog-actions">
        <button type="button" className="primary" data-focus onClick={props.onClose}>
          {t("action-close")}
        </button>
      </div>
    </Modal>
  );
}

export function ImportNotes({ report }: { report: ImportReport }) {
  return (
    <>
      <h3>{t("import-notes")}</h3>
      <ul className="import-notes">
        {report.notes.map((note) => (
          <li key={note.code + note.detail}>
            <WarningIcon aria-hidden />
            <span>
              {t(`import-${note.code}`, { detail: note.detail })}
              {note.count > 1 && ` (${note.count})`}
              {note.cue && <small>{t("import-in-cue", { cue: note.cue })}</small>}
            </span>
          </li>
        ))}
      </ul>
    </>
  );
}
