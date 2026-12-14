//! 托盘：图标与菜单的构建在 build.rs，菜单项的处理在 actions.rs。

mod actions;
mod build;
mod panel;

pub use actions::handle;
pub use build::{CLEAR, LIMIT_PREFIX, QUIT, SHOW, THEME, build};
pub use panel::{Cmd, Panel};
