# ADHD 卡点救援

桌面端的「卡点救援」工具：在不知所措的那一刻，帮你把任务拆成可以立刻做的下一步，并陪你把这几分钟走完。

不是日程表，也不是打卡器。没有红色失败态、没有连续天数、没有完成率。

## 能力（MVP）

- **捕获 + 拆解**：全局热键记下一个念头，规则引擎 <50ms 给出第一步；AI 可选增强。
- **专注计时**：主窗与悬浮条计时，暂停/继续/延长；所有结束方式都计入正向证据。
- **卡点解药**：太大事、太模糊、太害怕、没力气——按卡点给一个很小的动作。
- **每日计划与能量适配**：按当天能量规划，超容量只提示、不阻断。
- **自我关怀与证据回顾**：用具体事实代替评价，回看“我实际做了什么”。

数据全部留在本机：SQLite + 系统钥匙串加密。云端 AI 默认需要单独同意，发送前会遮蔽链接、邮箱、手机号与证件号。

## 技术栈

- 桌面壳：Tauri 2（四窗口：main / capture / bar / settings）
- 前端：React 19 + TypeScript + Tailwind CSS 4 + Zustand
- 后端：Rust workspace（domain / store / intelligence / shell / src-tauri）

## 本地开发

```bash
pnpm install
pnpm dev            # 浏览器 + mock 传输层
pnpm tauri dev      # 真实桌面壳
```

要求：Node ≥ 20.19、pnpm 10、Rust 1.95（见 `rust-toolchain.toml`）。

### 可选：接入云端 AI

AI 增强是可选项，不配置时规则模式完整可用。配置通过环境变量注入（密钥不落盘、不进日志）：

```bash
export ADHD_LLM_BASE_URL="https://your-endpoint/v1"
export ADHD_LLM_MODEL="your-model"
export ADHD_LLM_API_KEY="..."
```

还需在设置页打开云端开关，并单独同意「云端 LLM」。

## 验证

```bash
cargo test --workspace          # 351 passed
cargo check --workspace --all-targets
pnpm typecheck && pnpm lint
pnpm build
```

## 打包与发布

本地打包：

```bash
pnpm tauri build --bundles app,dmg                      # macOS
pnpm tauri build --bundles msi,nsis                     # Windows
```

CI 发布：推送 `v*` 标签（或在 Actions 里手动触发 `Release`）会构建并发布安装包：

```bash
git tag vX.Y.Z && git push origin vX.Y.Z
```

- macOS：`aarch64-apple-darwin`（Apple Silicon），产出 `.dmg`
- Windows：`x86_64-pc-windows-msvc`，产出 `.msi` 与 NSIS `.exe`

当前构建**未签名**：macOS Gatekeeper 可能以“应用已损坏”拦截，右键打开也未必能绕过；不要关闭 Gatekeeper，请使用完成签名和公证的版本。Windows 安装包未签名，SmartScreen 可能提示风险。

## 许可证

MIT，见 `LICENSE`。
