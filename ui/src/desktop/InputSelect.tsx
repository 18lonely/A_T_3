import type { Input } from "../shared/bindings/Input";
import type { InputRef } from "../shared/bindings/InputRef";
import { t } from "../shared/i18n";
import { inputOptions, refId, refLabel } from "../shared/overlays";

/** Chọn một input vMix. Input đã chọn mà vMix không còn vẫn hiện, để thấy nó đang trỏ vào đâu. */
export function InputSelect(props: {
  id?: string;
  value: InputRef | null;
  inputs: Input[] | null;
  /** Chữ của lựa chọn trống. Không có thì bắt buộc phải chọn. */
  none?: string;
  /** Chỉ hiện các input này. */
  only?: (input: Input) => boolean;
  onChange: (input: InputRef | null) => void;
}) {
  const list = props.inputs?.filter((input) => props.only?.(input) ?? true) ?? null;
  const options = inputOptions(props.value, list, []);
  return (
    <select
      id={props.id}
      value={props.value ? refId(props.value) : ""}
      onChange={(event) => props.onChange(options.find((ref) => refId(ref) === event.target.value) ?? null)}
    >
      {(props.none !== undefined || !props.value) && <option value="">{props.none ?? t("input-choose")}</option>}
      {options.map((ref) => (
        <option key={refId(ref)} value={refId(ref)}>
          {ref.number > 0 ? `${ref.number}. ` : ""}
          {refLabel(ref)}
        </option>
      ))}
    </select>
  );
}
