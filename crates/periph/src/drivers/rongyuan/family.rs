//! 芯片方案：同一方案的键盘命令号、报文布局、时序都一样，不同型号只差设备 ID、键位和功能（见 `models.rs`）。
//! 接一个新方案要有一把真机抓包验证，再在这里加一份配置；同方案的新型号只加型号条目。
//!
//! 报文都是 64 字节特性报告（报告 ID 0），第 0 字节是命令，再往后是参数和一个校验字节
//! （校验 = 0xFF − 它前面各字节之和）。
//!
//! # yc500（NJ98）
//!
//! 命令编号和报文布局来自 Keydous 驱动的界面代码（yc500 系列的协议类），2.4G 接收器的转发方式
//! 来自 2026-12-03 记录 Keydous 本地服务 iot_driver 对接收器的读写；都只参考事实、代码自行编写。
//! 2026-12-02 至 04 在 NJ98（有线 3151:4015、接收器 3151:4011）上实机验证。
//!
//! 读命令编号 ≥ 0x80，对应的写命令是它减 0x80；读命令的回包第 0 字节回显命令。
//! * 0x8F 设备信息：回包第 1–4 字节是设备 ID（小端 u32），NJ98 = 1021；
//! * 0x83 电量：回包第 1 字节是百分比，第 2 字节 1 = 充电中（插着线）；
//! * 0x84 / 0x04 回报率：第 1 字节是配置档（0），第 2 字节 1 / 2 / 4 / 8 = 1000 / 500 / 250 / 125 Hz；
//!   校验在第 7 字节；
//! * 0x87 / 0x07 灯效：第 1 字节模式，第 2 字节 = 4 − 速度（速度 0–4），第 3 字节亮度（0–4），
//!   第 4 字节选项（低 4 位 7 = 用第 5–7 字节的 RGB；自定义灯色时高 4 位是第几套），第 5–7 字节 RGB；
//!   写的时候校验在第 8 字节；
//! * 0x8C 分 6 块读当前那一套自定义灯色（每块 64 字节，每键 3 字节 RGB，按键盘矩阵顺序）；
//! * 0x14 改一个键的颜色：[14, 第几套, 矩阵序号, 0…]，第 7 字节校验，第 8–10 字节 RGB；
//! * 0x0C 分 7 块整张写当前那一套：[0C, 0, 长度低, 长度高, 块号, 0, 0]，第 7 字节校验，后面 56 字节数据。
//!
//! **经 2.4G 接收器**：命令报文和有线一样，发给接收器的厂商集合（FFFF:0002）；接收器把它转给键盘，
//! 等约 150 ms 后发 0xFC（取回复，全 0、不带校验），再读特性报告，读到的就是键盘的回复。
//! 不发 0xFC 直接读，读到的是接收器自己的状态（0xF7 的回包）。0x8F 的回复经接收器时命令字节会变成 0，
//! 所以不靠回显核对，改为核对设备 ID 在不在型号表里。
//! 接收器的 0xF7 状态只问接收器本身、不唤醒键盘：回包第 3 字节为 1 表示键盘不在线（睡着、关机或改用线连）。
//! 经接收器读颜色图时每块第 0 字节偶尔被清成 0；连续写入太快会丢（2026-12-04 实测：间隔 30–150 ms 都会丢，
//! 200 ms 以上才稳），而且写入没有回应。
//! 有线改单键颜色后，要过约 200–300 ms 才读得到新颜色（2026-12-05 实测），读回核对要反复读一会儿。

use std::time::Duration;

/// 一个芯片方案的全部协议参数。
pub struct Family {
    /// 方案名（Keydous 驱动里协议类的名字）
    pub name: &'static str,
    /// 用这个方案的键盘和接收器的厂商 ID。诊断导出时，只向这些厂商的设备发只读的设备信息查询
    pub vendor_ids: &'static [u16],
    pub cmd: Commands,
    /// 读命令、回报率、单键颜色、整张写入的校验位置（不含报告 ID）
    pub checksum_at: usize,
    /// 写灯效时的校验位置
    pub light_checksum_at: usize,
    /// 回报率 Hz 和协议里的编码
    pub rates: &'static [(u16, u8)],
    pub light: Lighting,
    pub picture: Picture,
    pub timing: Timing,
}

pub struct Commands {
    pub info: u8,
    pub battery: u8,
    pub get_rate: u8,
    pub set_rate: u8,
    pub get_light: u8,
    pub set_light: u8,
    pub get_picture: u8,
    pub set_key_color: u8,
    pub set_picture: u8,
    /// 接收器自己的命令：查状态（不转发给键盘）
    pub dongle_status: u8,
    /// 接收器自己的命令：取键盘的回复
    pub dongle_fetch: u8,
}

/// 灯效模式和字段范围（只列星枢会写的几种模式）。
pub struct Lighting {
    pub off: u8,
    pub static_: u8,
    pub breathe: u8,
    pub neon: u8,
    /// 自定义灯色：选项字节高 4 位是第几套（从 0 起）
    pub picture: u8,
    pub max_speed: u8,
    pub max_brightness: u8,
    /// 选项字节低 4 位：用报文里的 RGB
    pub option_rgb: u8,
    /// 切到自定义灯色时 RGB 字段固定写的值（照 Keydous）
    pub picture_rgb: [u8; 3],
    /// 写纯白时换成的颜色（Keydous 从不发纯白，照做）
    pub white: [u8; 3],
}

/// 自定义灯色的颜色图。
pub struct Picture {
    /// 读：分几块，每块 64 字节
    pub read_chunks: u8,
    /// 整张写：分几块、每块多少字节数据
    pub write_chunks: usize,
    pub write_chunk: usize,
}

impl Picture {
    /// 整张颜色图的字节数（每键 3 字节，所以矩阵最多 len / 3 个位置）。
    pub const fn len(&self) -> usize {
        64 * self.read_chunks as usize
    }
}

pub struct Timing {
    /// 有线：发完读命令后取回包，最多试几次、每次间隔多久
    pub tries: usize,
    pub gap: Duration,
    /// 接收器：转发给键盘后等多久再取回复、取回复后再等多久读、最多试几次
    pub forward_wait: Duration,
    pub fetch_wait: Duration,
    pub dongle_tries: usize,
    /// 写完等键盘存好再读回来核对、最多核对多久
    pub settle: Duration,
    pub confirm_within: Duration,
    /// 逐键改色后读回核对，读不到新颜色时隔多久再读
    pub verify_gap: Duration,
    /// 逐键改色时每条命令之间隔多久
    pub key_gap_wired: Duration,
    pub key_gap_dongle: Duration,
    /// 整张写入时每块之间隔多久
    pub picture_gap_wired: Duration,
    pub picture_gap_dongle: Duration,
}

/// 所有方案（诊断导出时按厂商 ID 挑要试的）。
pub const FAMILIES: &[&Family] = &[&YC500];

pub const YC500: Family = Family {
    name: "yc500",
    // Keydous 驱动设备表里 yc500 方案的 418 个条目都是这个 VID（2026-12-05 统计）
    vendor_ids: &[0x3151],
    cmd: Commands {
        info: 0x8F,
        battery: 0x83,
        get_rate: 0x84,
        set_rate: 0x04,
        get_light: 0x87,
        set_light: 0x07,
        get_picture: 0x8C,
        set_key_color: 0x14,
        set_picture: 0x0C,
        dongle_status: 0xF7,
        dongle_fetch: 0xFC,
    },
    checksum_at: 7,
    light_checksum_at: 8,
    rates: &[(1000, 1), (500, 2), (250, 4), (125, 8)],
    light: Lighting {
        off: 0,
        static_: 1,
        breathe: 2,
        neon: 3,
        picture: 13,
        max_speed: 4,
        max_brightness: 4,
        option_rgb: 7,
        picture_rgb: [0x00, 0xC8, 0xC8],
        white: [0xFA, 0xFF, 0xFA],
    },
    picture: Picture { read_chunks: 6, write_chunks: 7, write_chunk: 56 },
    timing: Timing {
        tries: 5,
        gap: Duration::from_millis(15),
        // Keydous 等约 150 ms
        forward_wait: Duration::from_millis(150),
        fetch_wait: Duration::from_millis(30),
        dongle_tries: 3,
        // Keydous 驱动写灯效后等 500 ms；改回报率后要等约 1 s 才读得到新值
        settle: Duration::from_millis(500),
        confirm_within: Duration::from_millis(2500),
        verify_gap: Duration::from_millis(100),
        key_gap_wired: Duration::from_millis(5),
        // 经接收器 200 ms 以上才稳（2026-12-04 实测）
        key_gap_dongle: Duration::from_millis(250),
        // 有线照 Keydous 的 20 ms；经接收器 250 ms 实测 7 块全部写进
        picture_gap_wired: Duration::from_millis(20),
        picture_gap_dongle: Duration::from_millis(250),
    },
};
