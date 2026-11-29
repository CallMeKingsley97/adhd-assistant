export type ClassPart = string | false | null | undefined;

/** 轻量 className 合并，不引入额外依赖。 */
export function cn(...parts: ClassPart[]): string {
  return parts.filter((part): part is string => Boolean(part)).join(" ");
}
