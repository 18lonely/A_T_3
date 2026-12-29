import { FluentBundle, FluentResource, type FluentVariable } from "@fluent/bundle";
import source from "./vi.ftl?raw";

const bundle = new FluentBundle("vi-VN", { useIsolating: false });
bundle.addResource(new FluentResource(source));

export function has(id: string): boolean {
  return bundle.hasMessage(id);
}

/** Lấy chuỗi giao diện. Mã không tồn tại thì trả về chính mã đó để dễ phát hiện. */
export function t(id: string, args?: Record<string, FluentVariable>): string {
  const pattern = bundle.getMessage(id)?.value;
  return pattern ? bundle.formatPattern(pattern, args) : id;
}
