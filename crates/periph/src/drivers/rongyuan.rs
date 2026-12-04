//! 容源（Rongyuan）方案键盘，目前是 Keydous NJ98：认型号、读电量，读写回报率和整体灯效。
//! 有线和 2.4G 接收器两种连接都支持；同一把键盘不管怎么连，都是同一张卡片（key 按设备 ID 定）。
//!
//! 命令编号和报文布局来自 Keydous 驱动的界面代码（yc500 系列的协议类），2.4G 接收器的转发方式
//! 来自 2026-12-03 记录 Keydous 本地服务 iot_driver 对接收器的读写；都只参考事实、代码自行编写。
//! 2026-12-02 / 03 在 NJ98（有线 3151:4015、接收器 3151:4011）上实机验证。
//!
//! 报文是 64 字节特性报告（报告 ID 0），第 0 字节是命令，再往后是参数和一个校验字节
//! （校验 = 0xFF − 它前面各字节之和）。读命令编号 ≥ 0x80，对应的写命令是它减 0x80；
//! 读命令的回包第 0 字节回显命令。
//! * 0x8F 设备信息：回包第 1–4 字节是设备 ID（小端 u32），NJ98 = 1021；
//! * 0x83 电量：回包第 1 字节是百分比，第 2 字节 1 = 充电中（插着线）；
//! * 0x84 / 0x04 回报率：第 1 字节是配置档（0），第 2 字节 1 / 2 / 4 / 8 = 1000 / 500 / 250 / 125 Hz；
//!   校验在第 7 字节；
//! * 0x87 / 0x07 灯效：第 1 字节模式，第 2 字节 = 4 − 速度（速度 0–4），第 3 字节亮度（0–4），
//!   第 4 字节选项（低 4 位 7 = 用第 5–7 字节的 RGB，8 = 彩色），第 5–7 字节 RGB；
//!   写的时候校验在第 8 字节。
//!
//! **经 2.4G 接收器**：命令报文和有线一样，发给接收器的厂商集合（FFFF:0002）；接收器把它转给键盘，
//! 等约 150 ms 后发 0xFC（取回复，全 0、不带校验），再读特性报告，读到的就是键盘的回复。
//! 不发 0xFC 直接读，读到的是接收器自己的状态（0xF7 的回包）。0x8F 的回复经接收器时命令字节会变成 0，
//! 所以不靠回显核对，改为核对设备 ID 在不在 [`MODELS`] 里。
//! 接收器的 0xF7 状态只问接收器本身、不唤醒键盘：回包第 3 字节为 1 表示键盘不在线（睡着、关机或改用线连）。
//!
//! **写入会存进键盘**（断电后保留），和罗技「只写临时值」不同；用户 2026-12-02 同意这样做。
//! 星枢只改整体灯效（关、常亮、呼吸、霓虹循环）和回报率，不动单键颜色、键位和宏的数据。
//! 从「自定义单键灯色」（模式 13）切到别的模式后，单键颜色数据还在，可以用键盘上的灯光键
//! 或 Keydous 驱动切回去。
//!
//! 安全：只向 [`WIRED`]、[`DONGLES`] 里的 VID/PID 的厂商自定义集合（FFFF:0002）发命令，先问设备 ID，
//! 在 [`MODELS`] 里认得才继续。接收器上连的不是认得的键盘时什么都不做，仍由 families 数据读电量。

use std::collections::HashMap;
use std::ffi::CString;
use std::time::Duration;

use hidapi::HidDevice;
use hidpp::battery::{Battery, ChargeState};
use hidpp::device::LedZone;
use hidpp::led::{EFFECT_BREATHE, EFFECT_CYCLE, EFFECT_OFF, EFFECT_STATIC, Effect, ZoneEffect};

use super::{ApplyError, Ctx, Driver};
use crate::model::{DeviceInfo, KeyColor, KeyLighting, Kind, Rate, Setting};

/// 已知的有线连接（VID, PID）。同一个 PID 可能对应多个型号，靠设备 ID 区分。
const WIRED: &[(u16, u16)] = &[(0x3151, 0x4015)];
/// 已知的 2.4G 接收器（VID, PID）。多家共用，接上的是哪把键盘要问了设备 ID 才知道。
const DONGLES: &[(u16, u16)] = &[(0x3151, 0x4011)];

struct Model {
    id: u32,
    brand: &'static str,
    name: &'static str,
    /// 型号 id，和界面、主题里的一致
    model: &'static str,
    /// 单键灯光：界面的键位数据名、键盘矩阵、键盘里能存几套自定义灯色
    keys: Option<(&'static str, &'static [u32; 128], u8)>,
}

/// 认得的设备 ID（来自 Keydous 驱动的设备表）。
const MODELS: &[Model] =
    &[Model { id: 1021, brand: "Keydous", name: "NJ98", model: "keydous:nj98", keys: Some(("nj98", &NJ98_MATRIX, 5)) }];

/// NJ98 的键盘矩阵：第 i 项是键盘里第 i 个灯位对应的按键，0 是空位。
/// 普通键是 `HID 键码 << 8`（即 `[0, 0, 键码, 0]`），特殊键是 4 字节编码（Fn `0A 01 00 00`、计算器 `03 00 92 01`、
/// 旋钮按下和左右转 `03 00 E2|E9|EA 00`）。按矩阵顺序排的事实数据，来自 Keydous 驱动里 NJ98 的默认键位表。
const NJ98_MATRIX: [u32; 128] = [
    0x00002900, 0x00003500, 0x00002B00, 0x00003900, 0x0000E100, 0x0000E000, 0x00000000, 0x00001E00, 0x00001400, 0x00000400,
    0x00000000, 0x00000000, 0x00003A00, 0x00001F00, 0x00001A00, 0x00001600, 0x00001D00, 0x0000E300, 0x00003B00, 0x00002000,
    0x00000800, 0x00000700, 0x00001B00, 0x0000E200, 0x00003C00, 0x00002100, 0x00001500, 0x00000900, 0x00000600, 0x00000000,
    0x00003D00, 0x00002200, 0x00001700, 0x00000A00, 0x00001900, 0x00000000, 0x00003E00, 0x00002300, 0x00001C00, 0x00000B00,
    0x00000500, 0x00002C00, 0x00003F00, 0x00002400, 0x00001800, 0x00000D00, 0x00001100, 0x00000000, 0x00004000, 0x00002500,
    0x00000C00, 0x00000E00, 0x00001000, 0x00000000, 0x00004100, 0x00002600, 0x00001200, 0x00000F00, 0x00003600, 0x0000E600,
    0x00004200, 0x00002700, 0x00001300, 0x00003300, 0x00003700, 0x0A010000, 0x00004300, 0x00002D00, 0x00002F00, 0x00003400,
    0x00003800, 0x0000E400, 0x00004400, 0x00002E00, 0x00003000, 0x00003200, 0x0000E500, 0x00005000, 0x00004500, 0x00002A00,
    0x00003100, 0x00002800, 0x00005200, 0x00005100, 0x00004C00, 0x00004B00, 0x00004E00, 0x00005C00, 0x00005900, 0x00004F00,
    0x03009201, 0x00005300, 0x00005F00, 0x00005D00, 0x00005A00, 0x00006200, 0x00000000, 0x00005400, 0x00006000, 0x00005E00,
    0x00005B00, 0x00006300, 0x0300E200, 0x00005500, 0x00006100, 0x00005600, 0x00005700, 0x00005800, 0x00000000, 0x0300EA00,
    0x0300E900, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000,
];

const CMD_GET_INFO: u8 = 0x8F;
const CMD_GET_BATTERY: u8 = 0x83;
const CMD_GET_REPORT_RATE: u8 = 0x84;
const CMD_SET_REPORT_RATE: u8 = 0x04;
const CMD_GET_LIGHT: u8 = 0x87;
const CMD_SET_LIGHT: u8 = 0x07;
/// 读自定义灯色（参数：配置档 0、块号 0–5，每块 64 字节、每键 3 字节 RGB）
const CMD_GET_PICTURE: u8 = 0x8C;
/// 改一个键的颜色（参数：第几套、矩阵序号；RGB 在校验之后的第 8–10 字节）
const CMD_SET_KEY_COLOR: u8 = 0x14;
/// 整张写当前那一套的颜色（参数：配置档 0、总长度 384 小端、块号 0–6；每块 56 字节数据跟在校验之后）
const CMD_SET_PICTURE: u8 = 0x0C;
const PICTURE_CHUNKS: u8 = 6;
const PICTURE_LEN: usize = 64 * PICTURE_CHUNKS as usize;
const PICTURE_WRITE_CHUNKS: usize = 7;
const PICTURE_WRITE_CHUNK: usize = 56;
/// 一次改超过这么多个键，就读出整张、改好、整张写回（快：经接收器 7 块约 2 秒；逐键要 250 ms 一个）
const BULK_KEYS: usize = 8;
/// 接收器自己的命令：查状态、取键盘的回复
const CMD_DONGLE_STATUS: u8 = 0xF7;
const CMD_DONGLE_FETCH: u8 = 0xFC;

/// 回报率和协议里的编码。
const RATES: [(u16, u8); 4] = [(1000, 1), (500, 2), (250, 4), (125, 8)];

/// 灯效模式（只列星枢会写的几种）。
const MODE_OFF: u8 = 0;
const MODE_STATIC: u8 = 1;
const MODE_BREATHE: u8 = 2;
const MODE_NEON: u8 = 3;
/// 自定义灯色：选项字节高 4 位是第几套（从 0 起）
const MODE_PICTURE: u8 = 13;
const MAX_SPEED: u8 = 4;
const MAX_BRIGHTNESS: u8 = 4;
/// 选项字节低 4 位：用报文里的 RGB
const OPTION_RGB: u8 = 7;

/// 有线：发完读命令后取回包，最多试几次、每次间隔多久。
const TRIES: usize = 5;
const GAP: Duration = Duration::from_millis(15);
/// 接收器：转发给键盘后等多久再取回复（Keydous 等约 150 ms），取回复后再等多久读；最多试几次。
const FORWARD_WAIT: Duration = Duration::from_millis(150);
const FETCH_WAIT: Duration = Duration::from_millis(30);
const DONGLE_TRIES: usize = 3;
/// 写完等键盘存好再读回来核对（Keydous 驱动写灯效后等 500 ms），最多核对多久。
const SETTLE: Duration = Duration::from_millis(500);
const CONFIRM_WITHIN: Duration = Duration::from_millis(2500);

/// 怎么连到键盘。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Link {
    Wired,
    Dongle,
}

#[derive(Default)]
pub struct Rongyuan {
    /// 设备 key -> HID 路径和连接方式（改设置时重新打开）
    paths: HashMap<String, (CString, Link)>,
    /// 接收器的 HID 路径 -> 这次运行里经它认出过的设备 ID
    owners: HashMap<CString, u32>,
    /// 这一轮认领的接收器（键盘不在它上面时，不让 families 再把它显示成「2.4G 键盘」）
    claims: Vec<(u16, u16)>,
    /// 设备 key -> 型号（改单键颜色时要用它的矩阵）
    models: HashMap<String, u32>,
    /// (设备 key, 第几套) -> 最近一次读到或写入的整张颜色图。大批量改色时拿它当底，
    /// 不用先经无线读一遍（读一整张要 18 次往返，会和按键抢通道）
    pictures: HashMap<(String, u8), Vec<u8>>,
}

impl Driver for Rongyuan {
    fn id(&self) -> &'static str {
        "rongyuan"
    }

    fn poll(&mut self, ctx: &Ctx) -> Vec<DeviceInfo> {
        self.claims.clear();
        let mut out: Vec<DeviceInfo> = Vec::new();
        // 先有线、再接收器：接收器上的键盘不在线时，要知道有线这边有没有认出键盘
        for link in [Link::Wired, Link::Dongle] {
            let known = if link == Link::Wired { WIRED } else { DONGLES };
            for info in ctx.api.device_list() {
                let ids = (info.vendor_id(), info.product_id());
                if !known.contains(&ids) || info.usage_page() != 0xFFFF || info.usage() != 0x0002 {
                    continue;
                }
                let Ok(dev) = ctx.api.open_path(info.path()) else { continue };
                if link == Link::Dongle {
                    match dongle_status(&dev) {
                        Some(true) => {}
                        // 键盘不在接收器上（睡着、关机或插着线）。认得这个接收器、或者有线已经认出键盘时
                        // 认领它，不另外显示；键盘的卡片由有线这边或 Hub 保留的上次读数显示
                        Some(false) => {
                            if self.owners.contains_key(info.path()) || !out.is_empty() {
                                self.claims.push(ids);
                            }
                            continue;
                        }
                        None => continue,
                    }
                }
                let Some(id) = read(&dev, link, CMD_GET_INFO).and_then(|r| parse_device_id(&r)) else { continue };
                let Some(m) = MODELS.iter().find(|m| m.id == id) else { continue };
                if link == Link::Dongle {
                    self.owners.insert(info.path().to_owned(), id);
                    self.claims.push(ids);
                }
                let key = device_key(id);
                if out.iter().any(|d| d.key == key) {
                    continue; // 有线和接收器同时读到同一把：用有线那份
                }
                let mut d = DeviceInfo::basic("rongyuan", key.clone(), m.name.into(), Kind::Keyboard);
                d.model = m.model.into();
                d.brand = m.brand.into();
                (d.conn, d.source) = match link {
                    Link::Wired => ("USB".into(), "容源协议（有线）".into()),
                    Link::Dongle => ("2.4G 接收器".into(), "容源协议（2.4G 接收器）".into()),
                };
                d.vid = Some(ids.0);
                d.pid = Some(ids.1);
                d.battery = read(&dev, link, CMD_GET_BATTERY).and_then(|r| parse_battery(&r));
                d.rate = read(&dev, link, CMD_GET_REPORT_RATE).and_then(|r| parse_report_rate(&r)).map(|hz| Rate {
                    current: hz,
                    choices: RATES.iter().rev().map(|(hz, _)| *hz).collect(),
                    writable: true,
                });
                if let Some((layout, _, slots)) = m.keys {
                    let light = read(&dev, link, CMD_GET_LIGHT);
                    d.key_lighting = Some(key_lighting(layout, slots, light.as_deref()));
                }
                self.models.insert(key.clone(), m.id);
                // 整个键盘当成一个灯区，支持关、常亮、呼吸、循环
                let effects = [EFFECT_OFF, EFFECT_STATIC, EFFECT_BREATHE, EFFECT_CYCLE];
                d.zones = vec![LedZone {
                    zone: 0,
                    location: 0,
                    effects: effects.iter().enumerate().map(|(i, id)| ZoneEffect { index: i as u8, id: *id }).collect(),
                }];
                self.paths.insert(key, (info.path().to_owned(), link));
                out.push(d);
            }
        }
        out
    }

    fn claimed_ids(&self) -> Vec<(u16, u16)> {
        self.claims.clone()
    }

    fn apply(&mut self, ctx: &Ctx, key: &str, setting: &Setting) -> Result<(), ApplyError> {
        let (path, link) = self.paths.get(key).ok_or_else(|| ApplyError::Failed("找不到这个设备".into()))?;
        let (path, link) = (path.clone(), *link);
        let dev = ctx.api.open_path(&path).map_err(|e| ApplyError::Stale(format!("打不开设备：{e}")))?;
        match setting {
            Setting::ReportRate(hz) => {
                let code = RATES.iter().find(|(r, _)| r == hz).map(|(_, c)| *c);
                let code = code.ok_or_else(|| ApplyError::Failed(format!("不支持 {hz} Hz")))?;
                write(&dev, &rate_payload(code))?;
                let mut last = None;
                let ok = confirm(&dev, link, CMD_GET_REPORT_RATE, |r| {
                    last = parse_report_rate(r);
                    last == Some(*hz)
                });
                if ok {
                    Ok(())
                } else {
                    Err(ApplyError::Failed(format!("写入后读回的回报率是 {last:?}，没有生效")))
                }
            }
            Setting::Effect(effect) => {
                let payload = light_payload(effect);
                write(&dev, &payload)?;
                if confirm(&dev, link, CMD_GET_LIGHT, |r| light_matches(r, &payload)) {
                    Ok(())
                } else {
                    Err(ApplyError::Failed("写入后读回的灯效不对，没有生效".into()))
                }
            }
            Setting::CustomLight { slot, brightness } => {
                let slots = self.model_of(key).and_then(|m| m.keys).map_or(0, |k| k.2);
                if *slot >= slots || *brightness > MAX_BRIGHTNESS {
                    return Err(ApplyError::Failed(format!("没有第 {} 套，或亮度超出 0–4", slot + 1)));
                }
                let payload = picture_light_payload(*slot, *brightness);
                write(&dev, &payload)?;
                if confirm(&dev, link, CMD_GET_LIGHT, |r| light_matches(r, &payload)) {
                    Ok(())
                } else {
                    Err(ApplyError::Failed("写入后读回的灯效不对，没有生效".into()))
                }
            }
            Setting::KeyColors { slot, colors } => {
                let matrix = self.model_of(key).and_then(|m| m.keys).map(|k| k.1);
                let matrix = matrix.ok_or_else(|| ApplyError::Failed("这个键盘没有单键灯光".into()))?;
                // 先全部换算成矩阵序号，有一个不认识就一个都不写
                let changes = colors
                    .iter()
                    .map(|c| matrix_index(matrix, c.code).map(|i| (i, c.rgb)))
                    .collect::<Option<Vec<_>>>()
                    .ok_or_else(|| ApplyError::Failed("有不认识的按键".into()))?;
                let cache_key = (key.to_string(), *slot);
                let mut cached = self.pictures.remove(&cache_key);
                let result = write_key_colors(&dev, link, *slot, &changes, &mut cached);
                if let Some(p) = cached {
                    self.pictures.insert(cache_key, p);
                }
                result
            }
            Setting::Dpi(_) => Err(ApplyError::Failed("键盘没有 DPI".into())),
        }
    }

    fn key_colors(&mut self, ctx: &Ctx, key: &str, slot: u8) -> Result<Vec<KeyColor>, ApplyError> {
        let matrix = self.model_of(key).and_then(|m| m.keys).map(|k| k.1);
        let matrix = matrix.ok_or_else(|| ApplyError::Failed("这个键盘没有单键灯光".into()))?;
        let (path, link) = self.paths.get(key).cloned().ok_or_else(|| ApplyError::Failed("找不到这个设备".into()))?;
        let dev = ctx.api.open_path(&path).map_err(|e| ApplyError::Stale(format!("打不开设备：{e}")))?;
        // 0x8C 读的是灯效里当前选中的那一套：先确认选中的就是要读的这一套
        let light = read(&dev, link, CMD_GET_LIGHT).ok_or_else(|| ApplyError::Failed("读不到当前灯效".into()))?;
        if picture_slot(&light) != Some(slot) {
            return Err(ApplyError::Failed(format!("键盘当前不是自定义灯色第 {} 套，先切过去再读", slot + 1)));
        }
        let picture = read_picture(&dev, link).ok_or_else(|| ApplyError::Failed("读自定义灯色失败".into()))?;
        let colors = picture_colors(matrix, &picture);
        self.pictures.insert((key.to_string(), slot), picture);
        Ok(colors)
    }
}

impl Rongyuan {
    fn model_of(&self, key: &str) -> Option<&'static Model> {
        let id = self.models.get(key)?;
        MODELS.iter().find(|m| m.id == *id)
    }
}

/// 连续写入时每条命令之间隔多久。经接收器写得太快会丢（2026-12-04 实测：间隔 30–150 ms 都会丢，
/// 200 ms 以上才稳），而且写入没有回应可等，只能留足间隔、写完读回核对。
const KEY_GAP_WIRED: Duration = Duration::from_millis(5);
const KEY_GAP_DONGLE: Duration = Duration::from_millis(250);
/// 整张写入时每块之间隔多久（有线照 Keydous 的 20 ms；经接收器 250 ms 实测 7 块全部写进）。
const PICTURE_GAP_WIRED: Duration = Duration::from_millis(20);
const PICTURE_GAP_DONGLE: Duration = Duration::from_millis(250);

/// 改第 `slot` 套里一些键的颜色，写完读回核对。只核对得了键盘当前正在用的那一套（0x8C 只读当前那套）；
/// 改的是别的套时只写不核对。键多就整张写（底图用缓存，没有才读），键少就逐键写。
/// 写入和核对都经同一条无线通道，和按键信号抢带宽，所以能省的往返都省：核对每块只读一次。
fn write_key_colors(
    dev: &HidDevice,
    link: Link,
    slot: u8,
    changes: &[(u8, [u8; 3])],
    cache: &mut Option<Vec<u8>>,
) -> Result<(), ApplyError> {
    let active = read(dev, link, CMD_GET_LIGHT).as_deref().and_then(picture_slot) == Some(slot);
    let fail = |m: &str| ApplyError::Failed(m.into());
    if changes.len() > BULK_KEYS && active {
        let mut picture = match cache.take() {
            Some(p) => p,
            None => read_picture(dev, link).ok_or_else(|| fail("读自定义灯色失败"))?,
        };
        apply_changes(&mut picture, changes);
        for _ in 0..2 {
            write_picture(dev, link, &picture)?;
            std::thread::sleep(SETTLE);
            if verify_picture(dev, link, &picture) {
                *cache = Some(picture);
                return Ok(());
            }
        }
        return Err(fail("整张写入后读回的颜色不对"));
    }
    let gap = if link == Link::Dongle { KEY_GAP_DONGLE } else { KEY_GAP_WIRED };
    let mut todo: Vec<(u8, [u8; 3])> = changes.to_vec();
    for _ in 0..3 {
        for &(i, rgb) in &todo {
            dev.send_feature_report(&key_color_payload(slot, i, rgb))
                .map_err(|e| ApplyError::Failed(format!("写入失败：{e}")))?;
            std::thread::sleep(gap);
        }
        if !active {
            // 改的不是键盘当前那一套，读不回来核对，写完就算
            todo.clear();
            break;
        }
        // 只读回改到的那几块，每块读一次
        let mut chunks: Vec<u8> = todo.iter().map(|(i, _)| (*i as usize * 3 / 64) as u8).collect();
        chunks.sort_unstable();
        chunks.dedup();
        let mut read_back = vec![0u8; PICTURE_LEN];
        for c in chunks {
            let data = raw_read(dev, link, &[CMD_GET_PICTURE, 0, c]).ok_or_else(|| fail("读回核对失败"))?;
            read_back[c as usize * 64..c as usize * 64 + 64].copy_from_slice(&data[..64]);
        }
        todo.retain(|&(i, rgb)| !pixel_matches(&read_back, i, rgb));
        if todo.is_empty() {
            break;
        }
    }
    if !todo.is_empty() {
        return Err(fail("有的键没写进去，再试一次"));
    }
    if let Some(p) = cache.as_mut() {
        apply_changes(p, changes);
    }
    Ok(())
}

/// 读回的某个键是不是写入的颜色。经接收器时每块第 0 字节偶尔被清成 0：落在块首、读到 0 的那个字节不算数。
fn pixel_matches(read_back: &[u8], index: u8, rgb: [u8; 3]) -> bool {
    (0..3).all(|j| {
        let at = index as usize * 3 + j;
        let got = read_back.get(at).copied().unwrap_or(0);
        got == rgb[j] || (at.is_multiple_of(64) && got == 0)
    })
}

/// 整张写完后核对：每块读一次，规则同 [`pixel_matches`]。
fn verify_picture(dev: &HidDevice, link: Link, expected: &[u8]) -> bool {
    (0..PICTURE_CHUNKS).all(|c| {
        let Some(got) = raw_read(dev, link, &[CMD_GET_PICTURE, 0, c]) else { return false };
        let want = &expected[c as usize * 64..c as usize * 64 + 64];
        got.len() >= 64 && got[1..64] == want[1..64] && (got[0] == want[0] || got[0] == 0)
    })
}

/// 把改动套到整张颜色图上。
fn apply_changes(picture: &mut [u8], changes: &[(u8, [u8; 3])]) {
    for &(i, rgb) in changes {
        if let Some(px) = picture.get_mut(i as usize * 3..i as usize * 3 + 3) {
            px.copy_from_slice(&rgb);
        }
    }
}

/// 读当前那一套的整张颜色图（384 字节）。
fn read_picture(dev: &HidDevice, link: Link) -> Option<Vec<u8>> {
    let mut picture = Vec::with_capacity(PICTURE_LEN);
    for chunk in 0..PICTURE_CHUNKS {
        picture.extend(read_picture_chunk(dev, link, chunk)?);
    }
    Some(picture)
}

/// 整张写当前那一套：7 块，每块 [0C, 0, 长度低, 长度高, 块号, 0, 0] 第 7 字节校验，后面 56 字节数据。
fn picture_payloads(picture: &[u8]) -> Vec<[u8; 65]> {
    let len = (PICTURE_LEN as u16).to_le_bytes();
    (0..PICTURE_WRITE_CHUNKS)
        .map(|c| {
            let mut b = frame(&[CMD_SET_PICTURE, 0, len[0], len[1], c as u8], 7);
            for (j, slot) in b[9..9 + PICTURE_WRITE_CHUNK].iter_mut().enumerate() {
                *slot = picture.get(c * PICTURE_WRITE_CHUNK + j).copied().unwrap_or(0);
            }
            b
        })
        .collect()
}

fn write_picture(dev: &HidDevice, link: Link, picture: &[u8]) -> Result<(), ApplyError> {
    let gap = if link == Link::Dongle { PICTURE_GAP_DONGLE } else { PICTURE_GAP_WIRED };
    for b in picture_payloads(picture) {
        dev.send_feature_report(&b).map_err(|e| ApplyError::Failed(format!("写入失败：{e}")))?;
        std::thread::sleep(gap);
    }
    Ok(())
}

/// 当前灯效（0x87 的回复）→ 单键灯光状态。读不到灯效时按「没在用自定义灯色」处理。
fn key_lighting(layout: &str, slots: u8, light: Option<&[u8]>) -> KeyLighting {
    let (active, slot, brightness) = match light {
        Some(r) if r.get(1) == Some(&MODE_PICTURE) => (true, r[4] >> 4, r[3].min(MAX_BRIGHTNESS)),
        _ => (false, 0, 2),
    };
    KeyLighting { layout: layout.into(), slots, active, slot: slot.min(slots.saturating_sub(1)), brightness }
}

/// 灯效回复里，如果是自定义灯色，返回第几套。
fn picture_slot(light: &[u8]) -> Option<u8> {
    (light.get(1) == Some(&MODE_PICTURE)).then(|| light[4] >> 4)
}

/// 切到自定义灯色第 `slot` 套。Keydous 写这个模式时 RGB 固定填 00 C8 C8、速度填 0，照做。
fn picture_light_payload(slot: u8, brightness: u8) -> [u8; 65] {
    frame(&[CMD_SET_LIGHT, MODE_PICTURE, MAX_SPEED, brightness, slot << 4, 0x00, 0xC8, 0xC8], 8)
}

/// 改一个键的颜色：[14, 第几套, 矩阵序号, 0…] 第 7 字节校验，第 8–10 字节 RGB（2026-12-04 实测）。
fn key_color_payload(slot: u8, index: u8, rgb: [u8; 3]) -> [u8; 65] {
    let mut b = frame(&[CMD_SET_KEY_COLOR, slot, index], 7);
    b[9..12].copy_from_slice(&rgb);
    b
}

/// 界面键码 → 矩阵序号：普通键找 `[0, 0, 键码, 0]`，特殊键按 4 字节编码找。
fn matrix_index(matrix: &[u32; 128], code: u32) -> Option<u8> {
    let target = if code <= 0xFF { code << 8 } else { code };
    (target != 0).then(|| matrix.iter().position(|&m| m == target)).flatten().map(|i| i as u8)
}

/// 整张颜色图 → 每个键的颜色（空位不返回）。
fn picture_colors(matrix: &[u32; 128], picture: &[u8]) -> Vec<KeyColor> {
    matrix
        .iter()
        .enumerate()
        .filter(|(_, m)| **m != 0)
        .filter_map(|(i, &m)| {
            let rgb = picture.get(i * 3..i * 3 + 3)?;
            let code = if m & 0xFFFF_00FF == 0 { m >> 8 } else { m };
            Some(KeyColor { code, rgb: [rgb[0], rgb[1], rgb[2]] })
        })
        .collect()
}

/// 读颜色图的一块（64 字节）。回复不带命令回显，经接收器时第 0 字节偶尔会被清成 0（2026-12-04 实测）：
/// 读 3 次，其余 63 字节一致才收，第 0 字节取几次里最大的那个。
fn read_picture_chunk(dev: &HidDevice, link: Link, chunk: u8) -> Option<Vec<u8>> {
    for _ in 0..4 {
        let reads: Vec<Vec<u8>> = (0..3).filter_map(|_| raw_read(dev, link, &[CMD_GET_PICTURE, 0, chunk])).collect();
        if reads.len() == 3 && reads.iter().all(|r| r.len() >= 64 && r[1..64] == reads[0][1..64]) {
            let mut c = reads[0][..64].to_vec();
            c[0] = reads.iter().map(|r| r[0]).max().unwrap_or(0);
            return Some(c);
        }
    }
    None
}

/// 发一条读命令，原样取回回复（不核对回显，给颜色图这种不带回显的回复用）。
fn raw_read(dev: &HidDevice, link: Link, payload: &[u8]) -> Option<Vec<u8>> {
    dev.send_feature_report(&frame(payload, 7)).ok()?;
    match link {
        Link::Wired => std::thread::sleep(GAP),
        Link::Dongle => {
            std::thread::sleep(FORWARD_WAIT);
            dev.send_feature_report(&fetch()).ok()?;
            std::thread::sleep(FETCH_WAIT);
        }
    }
    let mut r = [0u8; 65];
    let n = dev.get_feature_report(&mut r).ok()?;
    (n >= 65).then(|| r[1..n].to_vec())
}

/// 同一把键盘不管有线还是 2.4G，key 都一样，界面上就是同一张卡片。
fn device_key(id: u32) -> String {
    format!("rongyuan:{id}")
}

/// 把命令和参数放进 65 字节的报告（报告 ID 0），校验放在第 `checksum_at` 字节（不含报告 ID）。
fn frame(payload: &[u8], checksum_at: usize) -> [u8; 65] {
    debug_assert!(payload.len() <= checksum_at && checksum_at < 64);
    let mut b = [0u8; 65];
    b[1..=payload.len()].copy_from_slice(payload);
    let sum: u32 = b[1..=checksum_at].iter().map(|&x| u32::from(x)).sum();
    b[1 + checksum_at] = 0xFF - (sum & 0xFF) as u8;
    b
}

/// 读命令：只有命令字节和配置档 0，校验在第 7 字节。
fn request(cmd: u8) -> [u8; 65] {
    debug_assert!(cmd >= 0x80, "读命令的编号都 ≥ 0x80");
    frame(&[cmd], 7)
}

/// 接收器的「取回复」：全 0、不带校验（照 Keydous 的发法）。
fn fetch() -> [u8; 65] {
    let mut b = [0u8; 65];
    b[1] = CMD_DONGLE_FETCH;
    b
}

/// 回复是不是这条命令的：一般回显命令；0x8F 经接收器时命令字节是 0，交给设备 ID 核对。
/// 全 0 的回复不算：经接收器时，键盘还没回复（例如刚写完）接收器会给全 0。
fn reply_matches(cmd: u8, r: &[u8]) -> bool {
    let empty = r.iter().take(8).all(|&b| b == 0);
    !empty && (r.first() == Some(&cmd) || (cmd == CMD_GET_INFO && r.first() == Some(&0)))
}

/// 发一条读命令，取回这条命令的回复（去掉报告 ID）。
fn read(dev: &HidDevice, link: Link, cmd: u8) -> Option<Vec<u8>> {
    match link {
        Link::Wired => {
            dev.send_feature_report(&request(cmd)).ok()?;
            for _ in 0..TRIES {
                std::thread::sleep(GAP);
                let mut r = [0u8; 65];
                let n = dev.get_feature_report(&mut r).ok()?;
                if n >= 9 && r[1] == cmd {
                    return Some(r[1..n].to_vec());
                }
            }
            None
        }
        // Keydous 的服务每 2 秒也会问接收器一次状态，碰上了回复会对不上，重发几次
        Link::Dongle => (0..DONGLE_TRIES).find_map(|_| {
            dev.send_feature_report(&request(cmd)).ok()?;
            std::thread::sleep(FORWARD_WAIT);
            dev.send_feature_report(&fetch()).ok()?;
            std::thread::sleep(FETCH_WAIT);
            let mut r = [0u8; 65];
            let n = dev.get_feature_report(&mut r).ok()?;
            (n >= 9 && reply_matches(cmd, &r[1..n])).then(|| r[1..n].to_vec())
        }),
    }
}

/// 问接收器键盘在不在线（只问接收器，不转发给键盘）。读不到状态返回 None。
fn dongle_status(dev: &HidDevice) -> Option<bool> {
    dev.send_feature_report(&request(CMD_DONGLE_STATUS)).ok()?;
    std::thread::sleep(GAP);
    let mut r = [0u8; 65];
    let n = dev.get_feature_report(&mut r).ok()?;
    parse_dongle_status(&r[1..n])
}

/// 接收器状态（0xF7 的回包，去掉报告 ID）：第 6 字节是格式，格式 1、3 的第 3 字节、
/// 格式 2 的第 4 字节为 1 表示键盘不在线（和 families 数据 rongyuan_checksum 的读法一致）。
fn parse_dongle_status(r: &[u8]) -> Option<bool> {
    match *r.get(6)? {
        1 | 3 => Some(*r.get(3)? == 0),
        2 => Some(*r.get(4)? == 0),
        _ => None,
    }
}

/// 写完后反复读，直到读到写入的值，最多等 [`CONFIRM_WITHIN`]。改回报率时键盘要重新调整连接，
/// Keydous 也是等 1 秒才继续；刚写完立刻经接收器读会读到全 0（2026-12-03 实测，100 ms 后就正常）。
fn confirm(dev: &HidDevice, link: Link, cmd: u8, mut ok: impl FnMut(&[u8]) -> bool) -> bool {
    let end = std::time::Instant::now() + CONFIRM_WITHIN;
    while std::time::Instant::now() < end {
        if read(dev, link, cmd).is_some_and(|r| ok(&r)) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// 发一条已经拼好的写命令，等键盘存好。经接收器时接收器会转发，不用取回复（Keydous 也不取）。
fn write(dev: &HidDevice, report: &[u8; 65]) -> Result<(), ApplyError> {
    dev.send_feature_report(report).map_err(|e| ApplyError::Failed(format!("写入失败：{e}")))?;
    std::thread::sleep(SETTLE);
    Ok(())
}

fn rate_payload(code: u8) -> [u8; 65] {
    frame(&[CMD_SET_REPORT_RATE, 0, code], 7)
}

/// 呼吸、循环的周期（毫秒）→ 键盘的速度档（0 最慢，4 最快）。
fn speed_of(period_ms: u16) -> u8 {
    match period_ms {
        7000.. => 0,
        5000..=6999 => 1,
        3500..=4999 => 2,
        2000..=3499 => 3,
        _ => 4,
    }
}

/// 强度 1–100（0 表示 100）→ 亮度档 1–4。
fn brightness_of(intensity: u8) -> u8 {
    if intensity == 0 { MAX_BRIGHTNESS } else { intensity.min(100).div_ceil(25).max(1) }
}

/// 灯效 → 写命令。常亮的亮度已经由界面按比例缩放进颜色里，所以亮度给满。
fn light_payload(effect: &Effect) -> [u8; 65] {
    let (mode, speed, bright, option, rgb) = match *effect {
        Effect::Off => (MODE_OFF, 0, 0, 0, [0; 3]),
        Effect::Static { rgb } => (MODE_STATIC, 0, MAX_BRIGHTNESS, OPTION_RGB, rgb),
        Effect::Breathe { rgb, period_ms, intensity } => {
            (MODE_BREATHE, speed_of(period_ms), brightness_of(intensity), OPTION_RGB, rgb)
        }
        Effect::Cycle { period_ms, intensity } => (MODE_NEON, speed_of(period_ms), brightness_of(intensity), OPTION_RGB, [0; 3]),
    };
    // Keydous 驱动从不发纯白，换成 FA FF FA，照做
    let rgb = if rgb == [0xFF; 3] { [0xFA, 0xFF, 0xFA] } else { rgb };
    frame(&[CMD_SET_LIGHT, mode, MAX_SPEED - speed, bright, option, rgb[0], rgb[1], rgb[2]], 8)
}

/// 读回的灯效（去掉报告 ID 的回包）和刚写的是否一致：模式、速度、亮度、选项、RGB 七个字节。
/// 写命令的报告里第 0 字节是报告 ID、第 1 字节是命令，参数从第 2 字节开始。
fn light_matches(reply: &[u8], written: &[u8; 65]) -> bool {
    reply.first() == Some(&CMD_GET_LIGHT) && reply.get(1..8) == Some(&written[2..9])
}

fn parse_device_id(r: &[u8]) -> Option<u32> {
    (r.len() >= 5 && reply_matches(CMD_GET_INFO, r)).then(|| u32::from_le_bytes([r[1], r[2], r[3], r[4]]))
}

fn parse_battery(r: &[u8]) -> Option<Battery> {
    let percent = *r.get(1).filter(|_| r[0] == CMD_GET_BATTERY).filter(|p| (1..=100).contains(*p))?;
    // 第 2 字节：插着线时是 1，拔了线是 0（2026-12-02 / 03 实测）
    let state = match r.get(2) {
        Some(1) => ChargeState::Charging,
        Some(0) => ChargeState::Discharging,
        _ => ChargeState::Unknown,
    };
    Some(Battery { percent: Some(percent), level: None, state, millivolts: None })
}

fn parse_report_rate(r: &[u8]) -> Option<u16> {
    if r.first() != Some(&CMD_GET_REPORT_RATE) {
        return None;
    }
    let code = *r.get(2)?;
    RATES.iter().find(|(_, c)| *c == code).map(|(hz, _)| *hz)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 把实机抓到的回包（去掉报告 ID）补齐成 64 字节。
    fn reply(bytes: &[u8]) -> Vec<u8> {
        let mut v = bytes.to_vec();
        v.resize(64, 0);
        v
    }

    #[test]
    fn requests_carry_the_checksum() {
        // 和现在读接收器电量的 F7 一样：00 F7 00 00 00 00 00 00 08
        let f7 = request(0xF7);
        assert_eq!(&f7[..9], &[0x00, 0xF7, 0, 0, 0, 0, 0, 0, 0x08]);
        let r = request(CMD_GET_INFO);
        assert_eq!((r[1], r[8]), (0x8F, 0xFF - 0x8F));
        assert_eq!(r.len(), 65);
    }

    #[test]
    fn parses_replies_captured_from_nj98() {
        // 2026-12-02 NJ98 有线实测
        assert_eq!(parse_device_id(&reply(&[0x8F, 0xFD, 0x03, 0x00, 0x00, 0, 0, 0x70])), Some(1021));
        let b = parse_battery(&reply(&[0x83, 0x52, 0x01, 0, 0, 0, 0, 0x7C])).unwrap();
        assert_eq!((b.percent, b.state), (Some(82), ChargeState::Charging));
        assert_eq!(parse_report_rate(&reply(&[0x84, 0x00, 0x01, 0, 0, 0, 0, 0x7B])), Some(1000));
    }

    #[test]
    fn parses_replies_through_the_receiver() {
        // 2026-12-03 经 2.4G 接收器实测：0x8F 的命令字节变成 0，其余和有线一样
        assert_eq!(parse_device_id(&reply(&[0x00, 0xFD, 0x03, 0x00, 0x00, 0x01, 0x00, 0x70])), Some(1021));
        let b = parse_battery(&reply(&[0x83, 0x5D, 0x00, 0, 0, 0, 0, 0x7C])).unwrap();
        assert_eq!((b.percent, b.state), (Some(93), ChargeState::Discharging));
        // 没发 0xFC 时读到的接收器状态不是设备信息：拼出来的「ID」不在型号表里
        let stale = reply(&[0x00, 0x5D, 0x00, 0x00, 0x01, 0x01, 0x01, 0x68]);
        assert!(parse_device_id(&stale).is_none_or(|id| MODELS.iter().all(|m| m.id != id)));
        // 刚写完时接收器给的全 0 回复不算，要重试
        assert!(!reply_matches(CMD_GET_INFO, &reply(&[0; 8])));
        assert!(!reply_matches(CMD_GET_LIGHT, &reply(&[0; 8])));
        // 取回复：全 0、不带校验
        assert_eq!(&fetch()[..9], &[0x00, 0xFC, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(device_key(1021), "rongyuan:1021");
    }

    #[test]
    fn receiver_status_says_whether_the_keyboard_is_on_air() {
        // 2026-12-03 键盘走 2.4G：00 5D 00 00 01 01 01 68；插着线时第 3 字节是 1
        assert_eq!(parse_dongle_status(&reply(&[0x00, 0x5D, 0x00, 0x00, 0x01, 0x01, 0x01, 0x68])), Some(true));
        assert_eq!(parse_dongle_status(&reply(&[0x00, 0x52, 0x00, 0x01, 0x01, 0x00, 0x01, 0x68])), Some(false));
        assert_eq!(parse_dongle_status(&reply(&[0x00, 0x52, 0x00, 0x00, 0x00, 0x00, 0x09])), None);
    }

    #[test]
    fn rejects_wrong_or_empty_replies() {
        // 回包没回显命令（例如还是上一条的回包）不算
        assert_eq!(parse_device_id(&reply(&[0x83, 0xFD, 0x03])), None);
        assert!(parse_battery(&reply(&[0x83, 0x00])).is_none());
        assert!(parse_battery(&reply(&[0x83, 0xC8])).is_none());
        assert_eq!(parse_report_rate(&reply(&[0x84, 0x00, 0x03])), None);
        assert!(MODELS.iter().any(|m| m.id == 1021 && m.model == "keydous:nj98"));
    }

    #[test]
    fn report_rate_write() {
        // 04 00 01 … 校验在第 7 字节
        let p = rate_payload(1);
        assert_eq!(&p[..9], &[0x00, 0x04, 0x00, 0x01, 0, 0, 0, 0, 0xFF - 0x05]);
    }

    #[test]
    fn light_writes_follow_the_keydous_layout() {
        // 常亮红色：07 01 04 04 07 FF 00 00，校验在第 8 字节
        let p = light_payload(&Effect::Static { rgb: [0xFF, 0, 0] });
        let body = [0x07, 0x01, 0x04, 0x04, 0x07, 0xFF, 0x00, 0x00];
        let sum: u32 = body.iter().map(|&x| u32::from(x)).sum();
        assert_eq!(&p[1..9], &body);
        assert_eq!(p[9], 0xFF - (sum & 0xFF) as u8);
        // 关灯
        assert_eq!(&light_payload(&Effect::Off)[1..3], &[0x07, 0x00]);
        // 呼吸：4 秒一次 → 速度 2（第 2 字节 = 4 − 2），强度 60 → 亮度 3
        let b = light_payload(&Effect::Breathe { rgb: [0, 0x80, 0xFF], period_ms: 4000, intensity: 60 });
        assert_eq!(&b[1..9], &[0x07, 0x02, 0x02, 0x03, 0x07, 0x00, 0x80, 0xFF]);
        // 循环用霓虹模式；纯白换成 FA FF FA
        assert_eq!(light_payload(&Effect::Cycle { period_ms: 10000, intensity: 0 })[2], MODE_NEON);
        assert_eq!(&light_payload(&Effect::Static { rgb: [0xFF; 3] })[6..9], &[0xFA, 0xFF, 0xFA]);
    }

    #[test]
    fn readback_check_uses_the_parameter_bytes() {
        // 2026-12-02 实测：写常亮红色后读回 87 01 04 04 07 FF 00 00
        let written = light_payload(&Effect::Static { rgb: [0xFF, 0, 0] });
        assert!(light_matches(&reply(&[0x87, 0x01, 0x04, 0x04, 0x07, 0xFF, 0x00, 0x00]), &written));
        // 写呼吸蓝色（强度 100 → 亮度 4）后读回 87 02 02 04 07 00 80 FF
        let written = light_payload(&Effect::Breathe { rgb: [0, 0x80, 0xFF], period_ms: 4000, intensity: 100 });
        assert!(light_matches(&reply(&[0x87, 0x02, 0x02, 0x04, 0x07, 0x00, 0x80, 0xFF]), &written));
        // 颜色不一样、或者回包不是灯效，都不算
        assert!(!light_matches(&reply(&[0x87, 0x02, 0x02, 0x04, 0x07, 0x00, 0x80, 0xFE]), &written));
        assert!(!light_matches(&reply(&[0x84, 0x02, 0x02, 0x04, 0x07, 0x00, 0x80, 0xFF]), &written));
    }

    #[test]
    fn custom_light_state_and_payloads() {
        // 2026-12-04 实测：自定义灯色第 1 套 87 0D 04 02 00 00 C8 C8；第 3 套选项是 0x20；常亮不是自定义
        let s = key_lighting("nj98", 5, Some(&reply(&[0x87, 0x0D, 0x04, 0x02, 0x00, 0x00, 0xC8, 0xC8])));
        assert_eq!((s.active, s.slot, s.brightness, s.slots), (true, 0, 2, 5));
        let s = key_lighting("nj98", 5, Some(&reply(&[0x87, 0x0D, 0x04, 0x02, 0x20, 0x00, 0xC8, 0xC8])));
        assert_eq!((s.active, s.slot), (true, 2));
        assert!(!key_lighting("nj98", 5, Some(&reply(&[0x87, 0x01, 0x04, 0x04, 0x07, 0xE0, 0x60, 0x5F]))).active);
        assert_eq!(picture_slot(&reply(&[0x87, 0x0D, 0x04, 0x02, 0x10])), Some(1));
        // 切到第 2 套、亮度 2：07 0D 04 02 10 00 C8 C8，校验在第 8 字节
        assert_eq!(&picture_light_payload(1, 2)[1..9], &[0x07, 0x0D, 0x04, 0x02, 0x10, 0x00, 0xC8, 0xC8]);
        // 第 1 套 Esc 改成 EE129A：14 00 00 00 00 00 00 EB EE 12 9A（实测写入后读回一致）
        assert_eq!(&key_color_payload(0, 0, [0xEE, 0x12, 0x9A])[1..12], &[0x14, 0, 0, 0, 0, 0, 0, 0xEB, 0xEE, 0x12, 0x9A]);
    }

    #[test]
    fn picture_write_payloads() {
        // 7 块：[0C 00 80 01 块号 00 00 校验] + 56 字节数据（2026-12-04 经接收器实测整张写入后读回一致）
        let pic: Vec<u8> = (0..384).map(|i| i as u8).collect();
        let p = picture_payloads(&pic);
        assert_eq!(p.len(), 7);
        assert_eq!(&p[0][1..8], &[0x0C, 0x00, 0x80, 0x01, 0x00, 0x00, 0x00]);
        assert_eq!(p[0][8], 0xFF - ((0x0Cu32 + 0x80 + 0x01) & 0xFF) as u8);
        assert_eq!((p[0][9], p[0][64]), (0, 55));
        assert_eq!((p[6][5], p[6][9], p[6][9 + 47], p[6][9 + 48]), (6, (6 * 56) as u8, 127, 0)); // 384 之后补 0
        let mut pic = vec![0u8; 384];
        apply_changes(&mut pic, &[(0, [0xEE, 0x12, 0x9A]), (127, [1, 2, 3])]);
        assert_eq!((&pic[0..3], &pic[381..384]), (&[0xEE, 0x12, 0x9A][..], &[1, 2, 3][..]));
    }

    #[test]
    fn readback_tolerates_the_cleared_first_byte() {
        let mut rb = vec![0u8; 384];
        rb[3..6].copy_from_slice(&[1, 2, 3]);
        assert!(pixel_matches(&rb, 1, [1, 2, 3]));
        assert!(!pixel_matches(&rb, 1, [1, 2, 4]));
        // 第 0 个键的红色落在块首：读到 0 不算写错（接收器偶尔把它清成 0）
        rb[1..3].copy_from_slice(&[0x12, 0x9A]);
        assert!(pixel_matches(&rb, 0, [0xEE, 0x12, 0x9A]));
        rb[2] = 0;
        assert!(!pixel_matches(&rb, 0, [0xEE, 0x12, 0x9A]));
    }

    #[test]
    fn key_codes_map_to_matrix_positions() {
        // 普通键按 HID 键码，特殊键按界面键位数据里的 4 字节编码
        assert_eq!(matrix_index(&NJ98_MATRIX, 41), Some(0)); // Esc
        assert_eq!(matrix_index(&NJ98_MATRIX, 226), Some(23)); // 左 Alt，不是旋钮按下（03 00 E2 00）
        assert_eq!(matrix_index(&NJ98_MATRIX, 167_837_696), Some(65)); // Fn 0A 01 00 00
        assert_eq!(matrix_index(&NJ98_MATRIX, 50_369_025), Some(90)); // 计算器 03 00 92 01
        assert_eq!(matrix_index(&NJ98_MATRIX, 0), None);
        assert_eq!(matrix_index(&NJ98_MATRIX, 0x1234_5678), None);
        // 颜色图 → 键码：空位不返回，键码换回界面用的写法
        let mut pic = vec![0u8; 384];
        pic[0..3].copy_from_slice(&[0xEE, 0x12, 0x9A]);
        pic[65 * 3..65 * 3 + 3].copy_from_slice(&[1, 2, 3]);
        let colors = picture_colors(&NJ98_MATRIX, &pic);
        assert_eq!(colors.len(), NJ98_MATRIX.iter().filter(|m| **m != 0).count());
        assert_eq!(colors[0], KeyColor { code: 41, rgb: [0xEE, 0x12, 0x9A] });
        assert!(colors.contains(&KeyColor { code: 167_837_696, rgb: [1, 2, 3] }));
    }

    #[test]
    fn layout_keys_all_have_a_matrix_position() {
        // 界面键位数据里的每个非旋钮键都要能找到矩阵位置，否则那个键改不了色
        let js = include_str!("../../../../app/ui/js/keyboards/nj98.js");
        let body = &js[js.find("= [").unwrap() + 2..js.rfind(']').unwrap() + 1];
        let mut checked = 0;
        for entry in body.trim_start_matches('[').trim_end_matches(']').split("],[") {
            let parts: Vec<&str> = entry.trim_matches(|c| c == '[' || c == ']').split(',').collect();
            let code: u32 = parts[parts.len() - 6].parse().unwrap();
            let knob = parts[parts.len() - 1] == "1";
            if !knob {
                assert!(matrix_index(&NJ98_MATRIX, code).is_some(), "键码 {code} 找不到矩阵位置");
                checked += 1;
            }
        }
        assert!(checked >= 98, "只检查了 {checked} 个键");
    }

    #[test]
    fn speed_and_brightness_levels() {
        assert_eq!([speed_of(10000), speed_of(6000), speed_of(4000), speed_of(2500), speed_of(1000)], [0, 1, 2, 3, 4]);
        assert_eq!(
            [brightness_of(0), brightness_of(1), brightness_of(25), brightness_of(26), brightness_of(100)],
            [4, 1, 1, 2, 4]
        );
    }
}
