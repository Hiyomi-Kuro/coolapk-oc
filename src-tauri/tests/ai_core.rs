//! 无头 AI 核心集成测试：不编译 Tauri 命令层，只加载与平台无关的 AI 核心模块。
//! 通过 `cargo test --no-default-features --features web --test ai_core` 运行。
#![allow(dead_code)]
#[cfg(not(feature = "native"))]
#[path = "../src/ai/mod.rs"]
mod ai;
