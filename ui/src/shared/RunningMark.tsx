/**
 * Dấu cue đang chạy: hình tam giác có đường cắt cong trong logo RecMedia. Chỉ dùng cho việc này.
 * Cùng đường nét với `ui/public/logo.svg`.
 */
export function RunningMark({ label }: { label: string }) {
  return (
    <svg className="running" viewBox="70 52 104 116" role="img" aria-label={label}>
      <path d="M76 131.7V68Q76 59 84.5 59Q87.5 59 90.3 60.5L117.3 75.9Q104 104.5 76 131.7ZM124.2 79.7L161.5 101Q167.5 104.8 167.5 110.2Q167.5 115.5 161.5 119.3L89.5 160.2Q87 161.5 84.5 161.5Q76 161.5 76 152.5V141.3Q108.5 111 124.2 79.7Z" />
    </svg>
  );
}
