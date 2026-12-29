import { useEffect, useState } from "react";
import type { PlanBackend } from "../shared/backend";
import type { Recovery } from "../shared/bindings/Recovery";
import { baseName, minute } from "../shared/format";
import { t } from "../shared/i18n";
import { ClearIcon, NewPlanIcon, OpenIcon, RecentIcon, RestartIcon, WarningIcon } from "../shared/icons";
import { Logo } from "../shared/Logo";
import { IconButton } from "../shared/ui";

export function Welcome(props: {
  backend: PlanBackend;
  onCreate: () => void;
  onPick: () => void;
  onOpen: (path: string) => void;
}) {
  const [recent, setRecent] = useState<string[]>([]);
  useEffect(() => {
    void props.backend.settings().then((settings) => setRecent(settings.recent));
  }, [props.backend]);

  return (
    <div className="welcome">
      <Logo />
      <h2>{t("welcome-title")}</h2>
      <p>{t("welcome-hint")}</p>
      <div className="actions">
        <button type="button" className="primary" onClick={props.onCreate}>
          <NewPlanIcon aria-hidden />
          {t("welcome-new")}
        </button>
        <button type="button" onClick={props.onPick}>
          <OpenIcon aria-hidden />
          {t("welcome-open")}
        </button>
      </div>
      <h3>{t("welcome-recent")}</h3>
      {recent.length === 0 && <p>{t("welcome-recent-none")}</p>}
      <ul>
        {recent.map((path) => (
          <li key={path}>
            <button type="button" onClick={() => props.onOpen(path)} title={path}>
              <RecentIcon aria-hidden />
              <span>
                <b>{baseName(path)}</b>
                <small>{path}</small>
              </span>
            </button>
            <IconButton
              label={t("welcome-forget")}
              onClick={() => {
                setRecent(recent.filter((other) => other !== path));
                void props.backend.forgetRecent(path);
              }}
            >
              <ClearIcon aria-hidden />
            </IconButton>
          </li>
        ))}
      </ul>
    </div>
  );
}

export function RecoveryBanner(props: { recovery: Recovery; onRestore: () => void; onDiscard: () => void }) {
  return (
    <div className="notice banner" role="alert">
      <WarningIcon aria-hidden />
      <div>
        <strong>{t("recovery-title", { name: props.recovery.name })}</strong>
        <p>{t("recovery-body", { time: minute(props.recovery.savedAt) })}</p>
      </div>
      <button type="button" className="primary" onClick={props.onRestore}>
        <RestartIcon aria-hidden />
        {t("recovery-restore")}
      </button>
      <button type="button" onClick={props.onDiscard}>
        {t("recovery-discard")}
      </button>
    </div>
  );
}
