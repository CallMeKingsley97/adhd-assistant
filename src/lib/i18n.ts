import zhCN from "../locales/zh-CN.json";

/** 极简 i18n：MVP 只有 zh-CN，en-US 预留。 */
const dictionaries: Record<string, Record<string, string>> = {
  "zh-CN": zhCN as Record<string, string>,
};

let activeLocale = "zh-CN";

export function setLocale(locale: string): void {
  if (dictionaries[locale]) activeLocale = locale;
}

export function t(key: string, vars?: Record<string, string | number>): string {
  const dict = dictionaries[activeLocale] ?? dictionaries["zh-CN"] ?? {};
  const template = dict[key] ?? key;
  if (!vars) return template;
  return template.replace(/\{(\w+)\}/g, (match, name: string) =>
    vars[name] === undefined ? match : String(vars[name]),
  );
}
