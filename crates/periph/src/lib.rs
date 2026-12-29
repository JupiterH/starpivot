//! 星枢的多品牌外设层。
//!
//! 结构参照了两个同类项目的做法：
//! * BatteryHub（Rust）：一次枚举 HID 设备、按驱动链逐个交给各品牌驱动，枚举结果缓存复用；
//! * myfinder-device-battery：简单的「发一条报文、读一个字节」类设备不写代码，
//!   用一份经过校验的 JSON 数据描述（[`drivers::families`]），新增型号只加数据。
//!
//! 对外只有 [`Hub`]：`poll` 读一轮全部设备，`apply` 按设备 key 修改设置。

pub mod alerts;
pub mod drivers;
mod dynamic_lighting;
pub mod history;
pub mod hub;
pub mod model;
pub mod schemes;
pub mod sysinfo;

pub use hub::Hub;
pub use model::{DeviceInfo, Dpi, KeyColor, KeyLighting, Kind, Notice, Rate, Setting};
