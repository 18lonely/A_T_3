import dark from "./brand/brand-dark.png";
import light from "./brand/brand-light.png";

/** Logo chữ RecMedia. Có hai bản theo giao diện tối và sáng, CSS chọn bản nào hiện. */
export function Logo() {
  return (
    <span className="wordmark">
      <img src={dark} alt="RecMedia" data-for="dark" />
      <img src={light} alt="RecMedia" data-for="light" />
    </span>
  );
}
