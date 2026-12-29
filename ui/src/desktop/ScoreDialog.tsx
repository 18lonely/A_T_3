import type { PlanBackend } from "../shared/backend";
import type { ScoreView } from "../shared/bindings/ScoreView";
import type { TickerView } from "../shared/bindings/TickerView";
import type { TitlesView } from "../shared/bindings/TitlesView";
import type { WebView } from "../shared/bindings/WebView";
import { t } from "../shared/i18n";
import { ScoreDesk } from "../shared/ScoreDesk";
import { ScoreMatch, ScoreStyles, ScoreTitles } from "../shared/ScoreSetup";
import { TickerDesk } from "../shared/TickerDesk";
import { Modal, Tabs, useStored } from "../shared/ui";

const TABS = ["desk", "match", "titles", "style", "ticker"] as const;

/** Bảng tỷ số và ticker trong app, cùng các phần với trang SCORE và TICKER. */
export function ScoreDialog(props: {
  backend: PlanBackend;
  score: ScoreView;
  titles: TitlesView;
  ticker: TickerView;
  web: WebView | null;
  onError: (title: string, body: string) => void;
  onClose: () => void;
}) {
  const { backend, score, titles, ticker, web, onError } = props;
  const [tab, setTab] = useStored<(typeof TABS)[number]>("score-tab", "desk");
  const address = web?.running ? (web.addresses[0]?.url ?? null) : null;
  return (
    <Modal
      wide
      title={t("score-open")}
      onClose={props.onClose}
      footer={
        <>
          <span className="muted settings-saved">{t("settings-saved")}</span>
          <button type="button" className="primary" onClick={props.onClose}>
            {t("action-close")}
          </button>
        </>
      }
    >
      <Tabs value={tab} onChange={setTab} options={TABS.map((value) => ({ value, label: t(`score-tab-${value}`) }))} />
      <div className="score-dialog" data-tab={tab}>
        {tab === "desk" && <ScoreDesk backend={backend} view={score} onError={onError} />}
        {tab === "match" && <ScoreMatch backend={backend} view={score} onError={onError} />}
        {tab === "titles" && <ScoreTitles backend={backend} titles={titles} onError={onError} />}
        {tab === "style" && <ScoreStyles backend={backend} view={score} address={address} />}
        {tab === "ticker" && <TickerDesk backend={backend} view={ticker} titles={titles} address={address} onError={onError} />}
      </div>
    </Modal>
  );
}
