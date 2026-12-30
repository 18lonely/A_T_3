import { useState } from "react";
import type { ModuleView } from "../shared/bindings/ModuleView";
import type { Plan } from "../shared/bindings/Plan";
import { length } from "../shared/format";
import { t } from "../shared/i18n";
import { AppendIcon } from "../shared/icons";
import { ImportNotes } from "./Dialogs";
import { Field, Modal } from "../shared/ui";

/** Nối kế hoạch con: chọn chỗ chèn và xem trước số cue mới (UC-03). */
export function ModuleDialog(props: {
  file: string;
  module: ModuleView;
  plan: Plan;
  selected: string | null;
  onInsert: (at: number) => void;
  onClose: () => void;
}) {
  const { module, plan } = props;
  const { cues } = plan;
  const [at, setAt] = useState(() => {
    const index = cues.findIndex((cue) => cue.id === props.selected);
    return index < 0 ? cues.length : index + 1;
  });
  return (
    <Modal title={t("module-title", { file: props.file })} onClose={props.onClose}>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          props.onInsert(at);
        }}
      >
        <p>{t("module-summary", { name: module.name, cues: module.cues, total: length(module.total) })}</p>
        <Field
          className="module-at"
          label={t("module-after")}
          help={
            <b>
              {module.cues === 1
                ? t("module-numbers-one", { first: at + 1 })
                : t("module-numbers", { first: at + 1, last: at + module.cues })}
            </b>
          }
        >
          <select data-focus value={at} onChange={(event) => setAt(Number(event.target.value))}>
            <option value={0}>{t("module-at-start")}</option>
            {cues.map((cue, index) => (
              <option key={cue.id} value={index + 1}>
                {index + 1}. {cue.name}
              </option>
            ))}
          </select>
        </Field>
        <p className="muted">{t("module-help")}</p>
        {module.report && module.report.notes.length > 0 && <ImportNotes report={module.report} />}
        <div className="dialog-actions">
          <button type="button" onClick={props.onClose}>
            {t("action-cancel")}
          </button>
          <button className="primary">
            <AppendIcon aria-hidden />
            {t("module-submit", { cues: module.cues })}
          </button>
        </div>
      </form>
    </Modal>
  );
}
