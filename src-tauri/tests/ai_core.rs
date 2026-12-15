//! 无头 AI 核心集成测试：不编译 Tauri 命令层，只加载与平台无关的 AI 核心模块。
#![allow(dead_code)]
#[path = "../src/ai/mod.rs"]
mod ai;
