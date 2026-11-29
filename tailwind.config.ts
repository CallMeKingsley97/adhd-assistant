/**
 * Tailwind CSS 4 采用 CSS-first 配置：设计令牌的权威来源是
 * `src/styles/tokens.css` 与 `src/styles/index.css` 中的 `@theme` 块。
 *
 * 本文件保留为工具链（IDE、设计走查、未来 CI 令牌扫描）的 JS 侧镜像，
 * 只导出令牌名称清单，不参与样式生成，避免两处颜色值漂移。
 */
export interface TokenCatalog {
  colors: readonly string[];
  fontSizes: readonly string[];
  spacing: readonly string[];
  radii: readonly string[];
  motion: readonly string[];
}

export const tokenCatalog: TokenCatalog = {
  colors: [
    "bg-canvas",
    "bg-surface",
    "bg-sunken",
    "border",
    "border-strong",
    "ink",
    "ink-secondary",
    "ink-tertiary",
    "action",
    "action-hover",
    "action-soft",
    "time",
    "time-soft",
    "evidence",
    "overtime",
    "focus-ring",
  ],
  fontSizes: [
    "text-display",
    "text-h1",
    "text-h2",
    "text-body",
    "text-body-strong",
    "text-caption",
    "text-micro",
    "text-timer",
  ],
  spacing: [
    "space-1",
    "space-2",
    "space-3",
    "space-4",
    "space-5",
    "space-6",
    "space-8",
    "space-10",
    "space-16",
  ],
  radii: ["radius-sm", "radius-md", "radius-lg", "radius-pill"],
  motion: ["capture", "result", "remedy", "ring"],
} as const;

export default {
  content: [
    "./index.html",
    "./capture.html",
    "./bar.html",
    "./settings.html",
    "./preview.html",
    "./src/**/*.{ts,tsx}",
  ],
  theme: {
    extend: {
      // 颜色不在此处定义：全部走 tokens.css 的 CSS 变量，支持运行时切换主题。
    },
  },
};
