import type { PtzBackend } from "../shared/backend";
import type { PtzView } from "../shared/bindings/PtzView";
import { t } from "../shared/i18n";
import { AddIcon, EditIcon } from "../shared/icons";
import { shownPair } from "../shared/ptz";
import { PtzPair, usePair } from "../shared/PtzCard";
import { IconButton } from "../shared/ui";

/** Bảng PTZ (S09): hai camera cùng lúc. */
export function PtzPanel(props: {
  backend: PtzBackend;
  view: PtzView;
  onSetup: () => void;
  onError: (title: string, error: unknown) => void;
}) {
  const { view, onSetup } = props;
  const { shown, pick } = usePair(view.cameras, shownPair);
  return (
    <div className="mixer ptz">
      <div className="toolbar">
        <h2>{t("ptz-title")}</h2>
        <IconButton label={t("ptz-setup")} onClick={onSetup}>
          <EditIcon aria-hidden />
        </IconButton>
      </div>
      <div className="panel-scroll">
        {view.cameras.length === 0 ? (
          <div className="ptz-empty">
            <p>{t("ptz-none")}</p>
            <button type="button" className="primary" onClick={onSetup}>
              <AddIcon aria-hidden />
              {t("camera-add")}
            </button>
          </div>
        ) : (
          <PtzPair backend={props.backend} cameras={view.cameras} shown={shown} active={view.active} onPick={pick} onError={props.onError} />
        )}
      </div>
    </div>
  );
}
