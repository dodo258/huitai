//! 会话台（huitai）。模块划分与依赖方向见 AGENTS.md「模块」：
//! `cli → ui → (index, quota, opener, host 客户端, export, clis) → sources → core`（`clis` 只依赖 `core`）；
//! `host`、`notify`、`hotkey`、`ime` 只依赖 `core`。

pub mod cli;
pub mod clis;
pub mod core;
pub mod export;
pub mod host;
pub mod hotkey;
pub mod ime;
pub mod index;
pub mod notify;
pub mod opener;
pub mod quota;
pub mod sources;
pub mod ui;

/// 测试用的临时目录，和 `tests/` 共用一份；不进发布产物。
#[cfg(test)]
#[path = "../tests/test_dir/mod.rs"]
mod test_dir;
