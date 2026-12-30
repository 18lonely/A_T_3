import type { MockInfo } from "../shared/bindings/MockInfo";
import { stamp } from "../shared/format";
import { t } from "../shared/i18n";
import { ConnectIcon, MockModeIcon } from "../shared/icons";
import { Modal } from "../shared/ui";

/** Thay chỗ Program và Preview, vì Mock Mode không có hình nào lên sóng. */
export function MockBanner(props: { mock: MockInfo; onOpen: () => void; onGoLive: () => void }) {
  return (
    <section className="mock">
      <MockModeIcon aria-hidden />
      <div>
        <strong>{t("mock-banner", { file: props.mock.name })}</strong>
        <p>{t("mock-banner-body", { time: stamp(props.mock.savedAt) })}</p>
        <div className="actions">
          <button type="button" className="primary" onClick={props.onGoLive}>
            <ConnectIcon aria-hidden />
            {t("mock-leave")}
          </button>
          <button type="button" onClick={props.onOpen}>
            {t("mock-open-other")}
          </button>
        </div>
      </div>
    </section>
  );
}

export function MockWithoutPicturesDialog({ onSave, onClose }: { onSave: () => void; onClose: () => void }) {
  return (
    <Modal title={t("mock-no-pictures-title")} onClose={onClose}>
      <p>{t("mock-no-pictures-body")}</p>
      <div className="dialog-actions">
        <button type="button" onClick={onClose}>
          {t("action-cancel")}
        </button>
        <button type="button" className="primary" data-focus onClick={onSave}>
          {t("mock-no-pictures-save")}
        </button>
      </div>
    </Modal>
  );
}
