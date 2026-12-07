# PRD：MONO PULSE（零度脉冲）整体 UI/UX 视觉与情绪价值重构

## 1. 背景与目标

现有「夕照书桌（Afterglow Desk）」界面采用传统左侧边栏 + 暖米/梅紫双栏卡片布局，整体偏保守，且专注结束仅弹出静态 Toast「记下了。」，缺乏对 ADHD 用户克服启动阻力的正向感官与情绪回馈。

本次重构以 **「MONO PULSE · 零度脉冲」** 为设计语言，借鉴 Braun / Teenage Engineering / VisionOS 的精密工业仪表美学，在**严守 ADHD 友好原则（零红色失败态、零完成率/连续天数焦虑、单任务聚焦、完整无障碍兜底）**的前提下达成以下目标：

1. **克制前卫的视觉体系**：92% 纯粹建筑黑白灰 + 8% 严格单一信号色（默认「炽橙信号 `#FF5500`」，支持在设置页切换「纯银黑白」「冷松单色」），彻底消除杂乱多色渐变。
2. **高情绪价值「破壁庆典引擎」**：将完成/推进/停靠升级为三阶差异化感官仪式（精密光束 Canvas + Web Audio 合成晶振和弦 + 几何刻录徽章 + ADHD 深度共情文案 + 情绪印章）。
3. **全窗口风格统一**：主窗口、悬浮专注条（`bar`）、快速捕获窗（`capture`）与设置窗口（`settings`）全部按同一设计令牌与工业仪表风格迭代。
4. **零破坏性变更**：保持全部 44 条 Tauri IPC 契约、SQLite schema、键盘快捷键与既有测试 100% 兼容。

---

## 2. 设计系统规范（Design Tokens）

### 2.1 色彩纪律（单色铁律）
- **曜石黑（Dark · Obsidian Matte）**：
  - 画布 `--bg-canvas: #09090b`（叠加 1px 微点阵与顶部极淡信号环境晕光）
  - 表面 `--bg-surface: #111114` / 抬升 `--bg-sunken: #18181c`
  - 边界 `--border: rgba(255, 255, 255, 0.09)` / 强边界 `--border-strong: rgba(255, 255, 255, 0.19)`
  - 墨色 `--ink: #fafafa` / 次要 `--ink-secondary: #a1a1aa` / 三级 `--ink-tertiary: #71717a`
- **钛瓷白（Light · Titanium Ceramic）**：
  - 画布 `--bg-canvas: #f4f4f1`
  - 表面 `--bg-surface: #ffffff` / 沉降 `--bg-sunken: #ecece8`
  - 边界 `--border: rgba(9, 9, 11, 0.09)` / 强边界 `--border-strong: rgba(9, 9, 11, 0.2)`
  - 墨色 `--ink: #09090b` / 次要 `--ink-secondary: #52525b` / 三级 `--ink-tertiary: #71717a`
- **唯一信号色（`data-accent`）**：
  - `vermilion`（默认 · 炽橙信号）：`#ff5500`（亮色 `#ea4c00`）
  - `chrome`（纯银黑白）：暗色 `#e4e4e7` / 亮色 `#18181b`
  - `sage`（冷松单色）：暗色 `#10b981` / 亮色 `#059669`
- **超时与中性语义**：超时保持冷静灰蓝 `--overtime`（暗色 `#94a3b8` / 亮色 `#475569`），绝不引入红色警示。

### 2.2 无障碍与动效边界
- 完整保留 `[data-contrast="high"]`、`[data-cvd="true"]`、`[data-motion="reduce"]`、`[data-motion="full"]` 与 `@media (prefers-reduced-motion: reduce)`。
- 减少动效开启时：自动跳过 3D 微倾、轨道粒子与庆典粒子爆发，直接展示清晰的几何徽章与高情绪价值肯定文案。

---

## 3. 核心功能与交互架构

```mermaid
flowchart LR
    A[顶部遥测栏 / ⌘N 捕获光束] -->|启动专注| B[聚光舱 3D Focus Monolith]
    B -->|磁吸点火 + 音效| C[心流反应堆 Chronograph Timer]
    C -->|突然卡住| D[紧急救援 HUD 01-04]
    D -->|压成 2 分钟微步| C
    C -->|搞定了 / 推进了一步 / 先停在这里| E[破壁庆典引擎 CelebrationOverlay]
    E -->|光针物理 + 合成和弦 + 情绪印章| F[行动星图 + 7 日证据账本]
```

### 3.1 主窗口空间重构（`MainShell`）
- **去侧边栏**：移除 196px 左侧栏，改为全画布聚焦舞台。
- **顶部集成遥测栏**：兼容 macOS 原生交通灯拖动区，集成品牌信号点、今日 `E1–E5` 能量指示条、进行中专注状态胶囊、`记下一件事 ⌘N` 与设置入口 `⌘,`。
- **底部悬浮玻璃空间坞（Spatial Dock）**：容纳「今天 / 记录 / 计划 / 时间」四个主视图，带弹簧 `layoutId` 单一信号色滑块；保留 `⌘1–4`、`⌘N`、`⌘,` 快捷键。

### 3.2 聚光舱（`NextStepView`）
- 居中 3D 光学微倾聚光单体（Focus Monolith），带鼠标跟随单色镜面高光（低动效模式自动降级为静态）。
- 步骤蓝图舱展示等宽遥测标签（`FIRST STEP` / `NN MIN` / `DONE WHEN`）与单一信号色流光主按钮「启动 N 分钟专注力场」。

### 3.3 心流反应堆（`TimerView` + `RingTimer`）
- 表盘升级为精密 60 刻度计时环（Chronograph）+ 底层单色轨道粒子 Canvas。
- 内置零依赖 Web Audio 专注声景切换（静音 / 布朗噪音 / 40Hz 柔波），退出专注自动释放音频节点。
- 舞台直接提供三档正向完成触发器（`● 搞定了` / `◐ 推进了一步` / `○ 先停在这里`），点击后进入快捷记录确认，提交后触发全屏「破壁庆典引擎」。

### 3.4 高情绪价值「破壁庆典引擎」（`CelebrationOverlay` + `src/lib/sensory.ts`）
- 挂载在 `MainShell` 顶层（经 `useUiStore` 驱动），避免 `TimerView` 卸载中断庆典动画。
- 三种结果独立感官反馈：
  - `completed`（破壁拿下）：信号色 + 纯白精密光针射流 + 雷达环 + 棱面菱形徽章 + Major9 晶振和弦。
  - `partial`（推进了一步）：纯银光点上升 + 半环进度徽章 + 轻快三度和弦。
  - `stopped_here`（先停在这里）：双层静水涟漪 + 珍珠同心圆徽章 + 温暖舒缓和弦。
- 文案库结合用户设置中的「语气风格（温和 / 中性 / 直接）」动态匹配，并提供一键情绪印章与「再放一次光束」。

### 3.5 行动星图与账本（`LedgerView` + `EvidenceStarChart`）
- 顶部新增「行动星图」Canvas 坐标图：将近 7 天真实证据映射为天文台星点（破壁=实心信号点、推进=实心墨点、停靠/自我关怀=空心环），点击星点可检视对应证据详情卡。
- 下方完整保留近 7 天事实列表与 `DayReviewCard`，信息零丢失。

### 3.6 卡点救援 HUD、计划与时间视图
- `BlockerGrid` / `BlockerFlow` 升级为 `01–04` 编号黑白诊断矩阵 + 单一信号色微解药卡片。
- `PlanView`、`EnergyPicker`、`TimeView`、`TaskRanking` 统一迁移至 MONO PULSE 色彩、等宽遥测字标与精简卡片语言。

### 3.7 悬浮条（`bar`）、捕获窗（`capture`）与设置页（`settings`）
- `BarView`：升级为纯黑精密陪伴胶囊，含底部 2px 信号色进度细线与三段呼吸波纹。
- `CaptureBar`：升级为 Raycast 风格极简光束框，带等宽延迟遥测与 `1/2/3` 快捷键条。
- `SettingsView` / `PrivacyView` / `LlmProfilesSection`：重构为 MONO PULSE 精密控制台（顶部毛玻璃顶栏 + 编号分组卡片 + 胶囊分页 + 新增「单一信号色」切换与「交互与庆典音效」开关/试听，经 `localStorage` 实时跨窗口同步）。

---

## 4. 回归测试与验收标准

1. **静态检查与构建**：`pnpm typecheck`、`pnpm lint`、`pnpm build` 全部通过（零警告/零错误）。
2. **契约与脚本回归**：
   - `node src/dev/verify-mock-time.mjs` 全部通过。
   - `node src/dev/verify-close-to-tray.mjs` 全部通过（确认 44 条 IPC 命令与托盘逻辑无回归）。
   - 新增 `node src/dev/verify-mono-pulse.mjs` 验证单色令牌完整性、感官模块安全降级与庆典状态机。
3. **后端回归**：`cargo test --workspace` 全部通过。
4. **界面渲染走查**：启动本地 mock 开发服务走查主窗（聚光舱 / 计时 / 庆典 / 星图 / 计划 / 时间）、设置页（通用 + 隐私）、悬浮条与捕获窗，确认无运行时异常与布局错位。
