# ADHD Assistant UI/UX Apple Design 重构需求文档 (PRD)

## 1. 目标与设计原则
在保留「夕照书桌 / Afterglow Desk」暖纸墨低刺激气质的基础上，引入 Apple Human Interface Guidelines (HIG) 与 *Designing Fluid Interfaces* 的工程工艺，打造兼具温暖感、呼吸感与极致效率的桌面应用体验。

### 核心准则
1. **暖调基因 × 苹果材质 (Materials & Depth)**：
   - 保留暖纸底色 (`#f7f4ef` / `#1e1a21`)、焦糖棕红主色 (`#7d423b` / `#f2bda1`)、鼠尾草绿时间色 (`#376554` / `#b0d6bb`) 与深梅紫聚光卡 (`#312432`)。
   - 引入 macOS 级半透明毛玻璃 (`backdrop-filter: blur(...) saturate(...)`)、顶部微光高光边线 (`inset 0 1px 0`)、分层阴影与 Vibrancy 文本对比。
   - 完整响应 `prefers-reduced-transparency`、`[data-contrast="high"]` 与 `[data-cvd="true"]`。
2. **可中断弹簧物理动效 (Springs & Continuity)**：
   - 引入 `motion` (`motion/react`)，全应用由 `<MotionConfig>` 统一接管，精确映射 `auto` (`user`) / `reduce` (`always`) / `full` (`never`)。
   - 默认 UI 过渡采用临界阻尼弹簧 (`damping: 1.0`, `duration: 0.32–0.4`)；拖拽/开关/弹性反馈采用轻微欠阻尼 (`bounce: 0.2`)；按压反馈在 `pointer-down` 即刻响应 (`scale: 0.97`)。
   - 使用 `layoutId` 实现侧栏导航、分段控件 (`Segmented`) 与设置页签的连续滑动指示器。
3. **光学排印与信息层级 (Typography & Hierarchy)**：
   - 尺寸驱动的动态字距 (`letter-spacing`: 大标题 `-0.02em`、正文 `0`、微标 `+0.02em`) 与反比行高。
   - 数字统一 `tabular-nums` (`tnum`)，保证计时器与统计数字零抖动。
4. **效率与浮窗打磨 (Efficiency & Floating Windows)**：
   - 主工作区支持键盘快捷切换 (`⌘1`–`⌘4` 切换页签、`⌘N` 呼出快速捕获、`⌘,` 打开设置)，并在视觉上克制提示。
   - `capture` 快速捕获窗与 `bar` 迷你悬浮条升级为高精度胶囊/浮窗材质，优化空间密度与过渡连贯性。

## 2. 架构与修改范围

| 层级 | 文件范围 | 重构内容 |
| :--- | :--- | :--- |
| 令牌与样式 | `src/styles/tokens.css`, `base.css`, `index.css`, `workspace.css` | 材质变量（毛玻璃背景、高光内边线、分层阴影）、光学字距、Reduced Transparency 降级、滚动边缘渐隐 |
| 动效基础 | `src/lib/motion.ts`, `src/app/providers.tsx` | Apple 弹簧预设 (`APPLE_SPRING`)、`MotionConfig` 与设置联动 |
| UI 原语 | `src/components/ui/*`, `src/components/ring-timer.tsx`, `evidence-card.tsx`, `ai-badge.tsx` | 按压微缩反馈、`Segmented` `layoutId` 滑块、`Dialog` 材质缩放进出、`Switch` 弹性拇指、`Toast` 胶囊弹入、`RingTimer` 呼吸光晕与刻度细节 |
| 主工作区与视图 | `main-shell.tsx`, `next-step-view.tsx`, `timer-view.tsx`, `plan-view.tsx`, `energy-picker.tsx`, `ledger-view.tsx`, `time-view.tsx`, `settings-view.tsx` | 毛玻璃侧栏与 `layoutId` 激活态、聚光卡景深与光晕、专注舞台层次感、计划/记录/时间页卡片与列表微交互 |
| 浮窗与流程 | `capture-bar.tsx`, `bar-view.tsx`, `breakdown-panel.tsx`, `blocker-flow.tsx` | Spotlight 级捕获窗、紧凑胶囊悬浮条、流式拆解与卡住救援平滑状态切换 |

## 3. 验证标准
- `pnpm build` (`tsc --noEmit && vite build`) 零错误通过。
- `pnpm lint` (ESLint) 零警告零错误通过。
- 所有无障碍属性 (`aria-current`, `aria-pressed`, `aria-checked`, `role`, `focus-visible`) 完整保留并增强。
- 减少动效 (`reduce`) 与高对比 (`high`) 模式下无闪烁、无偏移、无不可读透明叠层。
