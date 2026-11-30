# ADHD Focus Rescue

ADHD Focus Rescue is a desktop tool for moments when a task feels stuck. It helps turn an overwhelming thought into one small, immediately actionable next step—and supports you while you work on it.

It is not a calendar or a habit tracker. There are no failure states, streaks, or completion rates.

[简体中文](README.zh-CN.md)

## Features

- **Capture and break down** — Save a thought with a global shortcut. The local rules engine returns a first step in under 50 ms; optional AI can improve it.
- **Focus timer** — Start, pause, resume, or extend a session from the main window or floating bar. Every way of finishing can record positive evidence.
- **Getting unstuck** — Get one small, practical action when a task feels too large, vague, intimidating, or difficult to start.
- **Energy-aware daily planning** — Plan around the time and energy you have. Going over capacity prompts a review but does not block you.
- **Evidence and reflection** — Review what actually happened using concrete facts rather than performance scores.

Your data stays on your device in SQLite and the system keychain. Cloud AI is optional, requires separate consent, and redacts URLs, email addresses, phone numbers, and ID numbers before sending.

## Tech stack

- Desktop shell: Tauri 2 (main, capture, floating bar, and settings windows)
- Frontend: React 19, TypeScript, Tailwind CSS 4, and Zustand
- Backend: Rust workspace (domain, store, intelligence, shell, and Tauri app)

## Development

Requirements: Node.js 20.19+, pnpm 10, and Rust 1.95 (see `rust-toolchain.toml`).

```bash
pnpm install
pnpm dev            # Browser with mock transport
pnpm tauri dev      # Native desktop app
```

### Optional cloud AI

The local rules engine works without AI configuration. To enable an AI provider, set these environment variables; credentials are not persisted to disk or logs:

```bash
export ADHD_LLM_BASE_URL="https://your-endpoint/v1"
export ADHD_LLM_MODEL="your-model"
export ADHD_LLM_API_KEY="..."
```

Then enable cloud AI in Settings and grant separate consent for the cloud LLM.

## Validation

```bash
cargo test --workspace
cargo check --workspace --all-targets
pnpm typecheck && pnpm lint
pnpm build
```

## Build and release

Build locally:

```bash
pnpm tauri build --bundles app,dmg     # macOS
pnpm tauri build --bundles msi,nsis    # Windows
```

Push a `v*` tag or manually run the **Release** GitHub Actions workflow to build and publish installers:

```bash
git tag vX.Y.Z && git push origin vX.Y.Z
```

- macOS: `aarch64-apple-darwin` (Apple Silicon), producing a `.dmg`.
- Windows: `x86_64-pc-windows-msvc`, producing an `.msi` and NSIS `.exe` installer.

> **macOS security notice:** Current macOS builds are not signed with an Apple Developer ID or notarized. Gatekeeper may block them with an “app is damaged” warning. Right-click → Open may not bypass this warning. Do not disable Gatekeeper; use a signed and notarized build instead.

> **Windows security notice:** Builds are unsigned. SmartScreen may show a warning before installation.

## License

MIT. See [`LICENSE`](LICENSE).
