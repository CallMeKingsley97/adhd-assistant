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
| 主工作区与视图 | `main-shell.tsx`, `next-step-view.tsx`, `timer-view.tsx`, `plan-view.tsx`, `energy-picker.tsx`, `ledger-view.tsx`, `time-view.tsx`, `settings-view.tsx` | 毛玻璃侧栏与 `layoutId` 激活态、聚光卡景深与光晕、专注舞台层次感、时间页 Bento 指标卡与双栏 24h 节律画廊 |
| 浮窗与流程 | `capture-bar.tsx`, `bar-view.tsx`, `breakdown-panel.tsx`, `blocker-flow.tsx` | Spotlight 级玻璃命令面板、Dynamic Island 质感迷你悬浮条、流式拆解与卡住救援平滑状态切换 |

## 2.1 二期重点深化：时间页面与悬浮窗

1. **时间页面 (`src/features/time/`)**：
   - **Bento 指标概览条**：将单行文字概览升级为 3 栏 Bento 数据卡（专注总时长、专注段数、最长连续），保留 `tabular-nums` 等宽数字与无评分、无百分比的低刺激原则。
   - **桌面端双栏布局**：今日视图左侧展示 24h 纵轴纸带，右侧并排展示「时间分布」；7 天 / 30 天视图左侧展示带 `00/06/12/18/24` 标尺的迷你时间带画廊，右侧并排展示时间分布。
   - **24h 时间轴 (`TimeAxis`)**：增加昼夜时段环境带（晨/昼/暮/夜）、整点精细刻度、今日实时「现在」参考线，以及带 `AnimatePresence` 过渡的结构化详情检查卡；完整保留 `SessionPatternDefs` 色弱纹理。
   - **柔和分布 (`TaskRanking`)**：升级为带柔和渐变与高光边线的胶囊进度条，保留「以最长任务为满格、不出现名次与百分比」约束。
2. **悬浮窗 (`BarView` & `CaptureBar`)**：
   - **迷你悬浮条 (`BarView`)**：保持 `320×44` 尺寸与拖拽区不变；有专注会话时切换为深梅紫聚光胶囊（Dynamic Island / Live Activity 质感），配备呼吸状态环、等宽倒计时徽章与玻璃微按钮；空闲态保持暖调毛玻璃与清晰快捷入口。
   - **快速捕获窗 (`CaptureBar`)**：保持 `64px / 176px / 340px` 三态窗口高度约束；升级为 macOS Spotlight 级多层玻璃命令栏，输入态强化聚焦光晕与高光按钮，结果态增加「下一步」高光微卡与 `1/2/3` 快捷键帽动作坞。

## 3. 验证标准
- `pnpm build` (`tsc --noEmit && vite build`) 零错误通过。
- `pnpm lint` (ESLint) 零警告零错误通过。
- 所有无障碍属性 (`aria-current`, `aria-pressed`, `aria-checked`, `role`, `focus-visible`) 完整保留并增强。
- 减少动效 (`reduce`) 与高对比 (`high`) 模式下无闪烁、无偏移、无不可读透明叠层。
