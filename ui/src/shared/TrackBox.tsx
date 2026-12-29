import { useEffect, useState } from "react";
import type { CameraView } from "./bindings/CameraView";
import type { PtzCommand } from "./bindings/PtzCommand";
import type { TrackEdit } from "./bindings/TrackEdit";
import type { TrackLost } from "./bindings/TrackLost";
import type { TrackOnAir } from "./bindings/TrackOnAir";
import { t } from "./i18n";
import { BusyIcon, DoneIcon, FaceTrackingIcon, GroupIcon, HomeIcon, PauseIcon, SearchIcon, WarningIcon } from "./icons";
import { cameraBlocked } from "./ptz";
import { Segmented, useInOrder, useStored } from "./ui";

const ICONS = {
  off: FaceTrackingIcon,
  starting: BusyIcon,
  failed: WarningIcon,
  searching: SearchIcon,
  following: DoneIcon,
  lost: WarningIcon,
  returning: HomeIcon,
  hand: PauseIcon,
  still: PauseIcon,
};

/** Hai mục chọn dùng cả ở thẻ camera và trong phần khai báo. */
export function TrackChoices(props: {
  onAir: TrackOnAir;
  lost: TrackLost;
  lostPreset: number;
  presets: { number: number; name: string }[];
  onChange: (edit: TrackEdit) => void;
}) {
  const { onAir, lost, onChange } = props;
  return (
    <div className="track-choices">
      <span>{t("track-on-air")}</span>
      <Segmented
        label={t("track-on-air")}
        value={onAir}
        options={(["gentle", "still", "normal"] as const).map((value) => ({ value, label: t(`track-on-air-${value}`) }))}
        onChange={(onAir) => onChange({ onAir })}
      />
      <small>{t(`track-on-air-${onAir}-help`)}</small>
      <span>{t("track-when-lost")}</span>
      <Segmented
        label={t("track-when-lost")}
        value={lost}
        options={(["home", "preset", "stay"] as const).map((value) => ({ value, label: t(`track-when-lost-${value}`) }))}
        onChange={(lost) => onChange({ lost })}
      />
      {lost === "preset" && (
        <select aria-label={t("track-lost-preset")} value={props.lostPreset} onChange={(event) => onChange({ lostPreset: Number(event.target.value) })}>
          {props.presets.map(({ number, name }) => (
            <option key={number} value={number}>
              {[t("ptz-recall", { number }), name].filter(Boolean).join(" · ")}
            </option>
          ))}
        </select>
      )}
    </div>
  );
}

/** Phần tự động bám khuôn mặt trong thẻ camera (F-24). */
export function TrackBox({ camera, run, onError }: { camera: CameraView; run: (command: PtzCommand) => Promise<void>; onError: (error: unknown) => void }) {
  const { track } = camera;
  const [open, setOpen] = useStored<"yes" | "no">("ptz-track", "no");
  // Bật và tắt đều nói rõ muốn gì, nên bấm dồn dập trước khi vẽ lại cũng không thành ngược ý.
  const [wanted, setWanted] = useState<boolean | null>(null);
  useEffect(() => setWanted(null), [track.on, camera.id]);
  const on = wanted ?? track.on;
  const inOrder = useInOrder();
  const turn = (value: boolean) => {
    setWanted(value);
    inOrder(() => run({ cmd: "track", value })).catch((error) => {
      setWanted(null);
      onError(error);
    });
  };
  const edit = (value: TrackEdit) => void inOrder(() => run({ cmd: "trackedit", value })).catch(onError);
  const problem = track.on ? track.problem : null;
  const Icon = ICONS[track.state];
  if (!track.ready) {
    return (
      <p className="track-box muted">
        <FaceTrackingIcon aria-hidden />
        <span>{t("track-no-picture")}</span>
      </p>
    );
  }
  return (
    <div className="track-box" role="group" aria-label={t("track-title")}>
      <button type="button" className="track-more" aria-expanded={open === "yes"} onClick={() => setOpen(open === "yes" ? "no" : "yes")}>
        <GroupIcon className="chevron" aria-hidden />
        <FaceTrackingIcon aria-hidden />
        {t("track-title")}
      </button>
      {/* Đang bị khóa thì vẫn tắt được. */}
      <fieldset disabled={cameraBlocked(camera) && !track.on}>
        <Segmented
          label={t("track-title")}
          value={on ? "on" : "off"}
          options={[
            { value: "off", label: t("track-turn-off") },
            { value: "on", label: t("track-turn-on") },
          ]}
          onChange={(value) => turn(value === "on")}
        />
      </fieldset>
      {/* Luôn có mặt và luôn cao hai dòng, để mũi tên bên dưới không nhảy chỗ khi trạng thái đổi. */}
      <p className="track-note" data-warn={problem !== null || track.state === "lost"} data-following={track.state === "following"} role="status">
        <Icon aria-hidden />
        <span>
          <b>{t(`track-${track.state}`)}.</b> {t(problem ? `track-problem-${problem}` : `track-${track.state}-help`)}
          {track.on && track.unsure && !problem && track.state !== "hand" && ` ${t("track-unsure")}`}
        </span>
      </p>
      {open === "yes" && <TrackChoices {...track} presets={camera.presets} onChange={edit} />}
    </div>
  );
}
