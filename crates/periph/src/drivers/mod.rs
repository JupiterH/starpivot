//! 驱动链。每个驱动负责一类设备：从本轮共享的 HID 设备列表里挑出自己认识的，读出来交给 Hub。
//!
//! 新增一个品牌有两条路：
//! * 只读电量、协议是「发一条报文、在回包固定位置取一个字节」：写一份 JSON 放进
//!   `crates/periph/devices/`（内置）或用户的设备文件夹，不用改代码，见 [`families`]；
//! * 协议复杂或要写设备（DPI、灯光）：在这里加一个实现 [`Driver`] 的模块，并加进 [`builtin`]。

use std::path::Path;

use hidapi::HidApi;

use crate::model::{DeviceInfo, KeyColor, Notice, Setting};

pub mod families;
pub mod logitech;
pub mod playstation;
pub mod rongyuan;
pub mod system;
pub mod usb;

/// 一轮读取的上下文。
pub struct Ctx<'a> {
    /// 本轮共享的 HID 设备列表。
    pub api: &'a HidApi,
    /// 这一轮重新枚举过设备（插拔、手动刷新、到时间）。驱动可以借机丢掉缓存的句柄。
    pub rescanned: bool,
}

/// 修改设置失败的原因。
#[derive(Debug)]
pub enum ApplyError {
    /// HID 句柄失效（拔插过等），重新枚举后可以再试一次。
    Stale(String),
    /// 其他失败，再试也没用。
    Failed(String),
}

impl ApplyError {
    pub fn message(self) -> String {
        match self {
            ApplyError::Stale(m) | ApplyError::Failed(m) => m,
        }
    }
}

/// 给某个 VID/PID 的卡片的提示（见 [`Driver::notices`]）。
pub type IdNotice = ((u16, u16), Notice);

pub trait Driver: Send {
    /// 驱动名，也写进 [`DeviceInfo::driver`]。
    fn id(&self) -> &'static str;

    /// 读一轮。只返回自己认识的设备。
    fn poll(&mut self, ctx: &Ctx) -> Vec<DeviceInfo>;

    /// 修改一台设备的设置。key 是这个驱动上一轮返回过的设备 key。
    fn apply(&mut self, _ctx: &Ctx, _key: &str, _setting: &Setting) -> Result<(), ApplyError> {
        Err(ApplyError::Failed("这个设备还不支持修改设置".into()))
    }

    /// 读一台键盘第 `slot` 套自定义灯色里每个键的颜色。只有支持单键灯光的驱动实现。
    fn key_colors(&mut self, _ctx: &Ctx, _key: &str, _slot: u8) -> Result<Vec<KeyColor>, ApplyError> {
        Err(ApplyError::Failed("这个设备没有单键灯光".into()))
    }

    /// 这一轮认领了、但没有作为设备返回的 VID/PID（例如键盘改用线连接时它的 2.4G 接收器）。
    /// 后面只补漏的驱动看到这些 ID 就不再显示，避免同一把键盘出现两张卡片。
    fn claimed_ids(&self) -> Vec<(u16, u16)> {
        Vec::new()
    }

    /// 这一轮发现的、需要用户动手的问题：(VID/PID, 提示)。Hub 把它附到这个 VID/PID 的所有卡片上，
    /// 不管是哪个驱动显示的（例如接收器不转发查询时，键盘由 families 显示成通用的「2.4G 键盘」）。
    fn notices(&self) -> Vec<IdNotice> {
        Vec::new()
    }

    /// 读取数据文件时遇到的问题（只有 families 驱动会有），给界面显示。
    fn problems(&self) -> Vec<String> {
        Vec::new()
    }

    /// 诊断导出（用户点「复制诊断信息」时才调用）：对还不认识的设备做只读查询，每条结果一行文字，
    /// 帮助接入新型号。只能发确定只读的命令，不能写设备；结果里不放序列号和系统路径。
    fn diagnose(&mut self, _ctx: &Ctx) -> Vec<String> {
        Vec::new()
    }
}

/// 内置驱动，按优先级排列：专用驱动在前，通用的数据驱动其次，系统电量和 USB 有线外设最后（只补漏）。
pub fn builtin(user_devices_dir: Option<&Path>) -> Vec<Box<dyn Driver>> {
    vec![
        Box::new(logitech::Logitech::default()),
        Box::new(playstation::PlayStation),
        Box::new(rongyuan::Rongyuan::default()),
        Box::new(families::Families::load(user_devices_dir)),
        Box::new(system::SystemBattery::default()),
        Box::new(usb::Usb),
    ]
}
