//! 二进制入口。

// 在 macOS 上以 release 构建时不弹出控制台窗口。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    adhd_ai_assistant_lib::run();
}
