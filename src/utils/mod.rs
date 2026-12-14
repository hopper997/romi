//! 跨模块共用的小工具，按功能分文件。
//! 这里统一 re-export，调用点写 `crate::utils::xxx`，不必记它落在哪个子文件。

mod instance;
mod list;
mod logger;
mod paths;
mod result;
mod time;

pub use instance::single_instance;
pub use list::keep_place;
pub use logger::init as init_logger;
pub use paths::{data_dir, log_dir};
pub use result::checked;
pub use time::{init_local_offset, now_secs};
