//! 容源（Rongyuan）方案键盘：认型号、读电量，读写回报率、整体灯效和自定义单键灯色。
//! 有线和 2.4G 接收器两种连接都支持；同一把键盘不管怎么连，都是同一张卡片（key 按设备 ID 定）。
//! 同一轮读到两把同型号键盘时，第二把的 key 加上连接位置的短哈希，各自一张卡片、各自的灯色备份（见 [`key_for`]）。
//!
//! 分三块：
//! * `family.rs`：芯片方案（命令号、报文布局、时序），目前只有 yc500，协议细节写在那里；
//! * `models.rs`：型号表（设备 ID、VID/PID、功能、单键灯光矩阵），目前是 Keydous NJ98；
//! * 这里：按方案和型号收发报文的通用逻辑。同方案的新型号只加型号条目，不改这里。
//!
//! **写入会存进键盘**（断电后保留），和罗技「只写临时值」不同；用户 2026-12-02 同意这样做。
//! 星枢只改整体灯效、回报率和自定义单键灯色，不动键位和宏的数据。
//! 自定义灯色每一套第一次读或改时，程序会把原来的颜色备份到数据目录（见 app），可以恢复。
//!
//! 安全：只向型号表里列出的 VID/PID 的厂商自定义集合（FFFF:0002）发命令，先问设备 ID，
//! 在型号表里认得（方案、VID/PID 都对得上）才继续；型号没列的功能不读也不写。
//! 接收器上连的不是认得的键盘时什么都不做，仍由 families 数据读电量。
//! 例外是诊断导出（用户点「复制诊断信息」时）：向方案厂商 ID 的所有厂商自定义集合发一次只读的设备信息查询，
//! 找出还不认识的键盘的设备 ID（见 [`Driver::diagnose`]）。

mod family;
mod models;

use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::time::{Duration, Instant};

use hidapi::HidDevice;
use hidpp::battery::{Battery, ChargeState};
use hidpp::device::LedZone;
use hidpp::led::{EFFECT_BREATHE, EFFECT_CYCLE, EFFECT_OFF, EFFECT_STATIC, Effect, ZoneEffect};

use super::{ApplyError, Ctx, Driver, IdNotice};
use crate::model::{DeviceInfo, KeyColor, KeyLighting, Kind, Notice, Rate, Setting};
use family::Family;
use models::{KeyColors, Link, MODELS, Model};

/// 一次改超过这么多个键，就读出整张、改好、整张写回（快：经接收器 7 块约 2 秒；逐键要 250 ms 一个）
const BULK_KEYS: usize = 8;

/// 接收器报键盘在线、转发的查询却没有回应：连续这么多轮、并且从第一轮算起至少过了这么久，才提示用户。
/// 键盘刚唤醒时可能有一两次读不到；连着点几下刷新会很快凑够轮数，所以还要看时间
const SILENT_ROUNDS: u32 = 3;
const SILENT_FOR: Duration = Duration::from_secs(10);

#[derive(Default)]
pub struct Rongyuan {
    /// 设备 key -> HID 路径、连接方式和型号（改设置时重新打开）
    paths: HashMap<String, (CString, Link, &'static Model)>,
    /// 接收器的 HID 路径 -> 这次运行里经它认出过的设备 ID
    owners: HashMap<CString, u32>,
    /// 这一轮认领的接收器（键盘不在它上面时，不让 families 再把它显示成「2.4G 键盘」）
    claims: Vec<(u16, u16)>,
    /// (设备 key, 第几套) -> 最近一次读到或写入的整张颜色图。大批量改色时拿它当底，
    /// 不用先经无线读一遍（读一整张要 18 次往返，会和按键抢通道）
    pictures: HashMap<(String, u8), Vec<u8>>,
    /// 连接位置（序列号，没有就用 HID 路径）-> 上次给它的 key。同型号的两把键盘一直各用各的 key，
    /// 不会因为其中一把拔掉，另一把就换到它的卡片上
    places: HashMap<String, String>,
    /// 接收器的 HID 路径 -> 键盘有没有回应查询的记录。接收器拔掉就删，插回来重新数
    silences: HashMap<CString, Silence>,
    /// 这一轮给用户的提示（见 [`silence_notices`]）
    notices: Vec<IdNotice>,
}

impl Driver for Rongyuan {
    fn id(&self) -> &'static str {
        "rongyuan"
    }

    fn poll(&mut self, ctx: &Ctx) -> Vec<DeviceInfo> {
        self.claims.clear();
        self.silences.retain(|p, _| ctx.api.device_list().any(|i| i.path() == p.as_c_str()));
        let mut receivers: Vec<((u16, u16), Receiver)> = Vec::new();
        let mut out: Vec<DeviceInfo> = Vec::new();
        // 先有线、再接收器：接收器上的键盘不在线时，要知道有线这边有没有认出键盘
        for pass in [Link::Wired, Link::Dongle] {
            let mut found: Vec<Found> = Vec::new();
            for info in ctx.api.device_list() {
                if info.usage_page() != 0xFFFF || info.usage() != 0x0002 {
                    continue;
                }
                let ids = (info.vendor_id(), info.product_id());
                // 型号表里有这个 VID/PID 的方案才试；共用的接收器可能要试好几个方案
                let candidates: Vec<_> = models::candidates(MODELS, ids).into_iter().filter(|(link, _)| *link == pass).collect();
                if candidates.is_empty() {
                    continue;
                }
                let Ok(dev) = ctx.api.open_path(info.path()) else { continue };
                let mut hit = None;
                let mut asked = Asked::No;
                for (link, f) in candidates {
                    let conn = Conn { dev: &dev, link, f };
                    if link == Link::Dongle {
                        match dongle_status(&dev, f) {
                            Some(true) => {}
                            // 键盘不在接收器上（睡着、关机或插着线）。认得这个接收器、或者有线已经认出键盘时
                            // 认领它，不另外显示；键盘的卡片由有线这边或 Hub 保留的上次读数显示
                            Some(false) => {
                                if self.owners.contains_key(info.path()) || !out.is_empty() {
                                    self.claims.push(ids);
                                }
                                break;
                            }
                            None => continue,
                        }
                    }
                    let Some(id) = conn.read(f.cmd.info).and_then(|r| parse_device_id(f, &r)) else {
                        if matches!(asked, Asked::No) {
                            asked = Asked::Unanswered;
                        }
                        continue;
                    };
                    let model = models::find(MODELS, f, link, ids, id);
                    asked = Asked::Answered(model);
                    let Some(m) = model else { continue };
                    if link == Link::Dongle {
                        self.owners.insert(info.path().to_owned(), id);
                        self.claims.push(ids);
                    }
                    hit = Some((link, f, m, id));
                    break;
                }
                if pass == Link::Dongle {
                    let silence = self.silences.entry(info.path().to_owned()).or_default();
                    receivers.push((ids, silence.note(asked, Instant::now())));
                }
                if let Some((link, f, m, id)) = hit {
                    let place = place_of(info.serial_number(), info.path());
                    found.push(Found { dev, link, f, m, ids, id, place, path: info.path().to_owned() });
                }
            }
            // 接收器在键盘插着线时报「不在线」（2026-12-02 / 03 实测），所以同一轮有线和接收器都读到这个 ID，
            // 是两把同型号键盘，不是同一把：都显示。这一轮这种连接的都认出来以后再统一给 key，
            // 上次用过的位置先拿回自己的 key，免得按枚举顺序被新插上的同型号抢走。
            // 有线和接收器之间不这样留：走 2.4G 的那把插上线的一瞬间，接收器如果还报在线，会被当成两把，
            // 留给接收器的话这把键盘插线后就换了 key（名字、图片、灯色备份都对不上）。所以仍是有线先拿
            // rongyuan:{id}；代价是两把同型号一把走 2.4G、另一把插线时，有线那把拿走 2.4G 那把的 key
            let taken: Vec<String> = out.iter().map(|d| d.key.clone()).collect();
            let wanted: Vec<_> =
                found.iter().map(|x| (x.id, x.place.as_str(), self.places.get(&x.place).map(String::as_str))).collect();
            let keys = assign_keys(&wanted, &taken);
            for (x, key) in found.into_iter().zip(keys) {
                self.places.insert(x.place, key.clone());
                let conn = Conn { dev: &x.dev, link: x.link, f: x.f };
                let d = self.describe(&conn, x.m, x.ids, key, &x.path);
                out.push(d);
            }
        }
        self.notices = silence_notices(&receivers);
        out
    }

    fn claimed_ids(&self) -> Vec<(u16, u16)> {
        self.claims.clone()
    }

    fn notices(&self) -> Vec<IdNotice> {
        self.notices.clone()
    }

    /// 诊断：向方案厂商 ID（yc500 是 3151）的每个厂商自定义集合问一次设备 ID（0x8F，只读），
    /// 不管型号表里有没有。用来给还不认识的键盘找设备 ID、确认它是不是这个方案。
    fn diagnose(&mut self, ctx: &Ctx) -> Vec<String> {
        let mut out = Vec::new();
        for info in ctx.api.device_list() {
            if info.usage_page() != 0xFFFF || info.usage() != 0x0002 {
                continue;
            }
            let ids = (info.vendor_id(), info.product_id());
            let families: Vec<&'static Family> =
                family::FAMILIES.iter().copied().filter(|f| f.vendor_ids.contains(&ids.0)).collect();
            if families.is_empty() {
                continue;
            }
            let Ok(dev) = ctx.api.open_path(info.path()) else {
                out.push(format!("容源 {:04X}:{:04X}：打不开（可能被别的程序占用）", ids.0, ids.1));
                continue;
            };
            let known = self.silences.get(info.path()).and_then(|s| s.known);
            for f in families {
                out.push(format!(
                    "容源 {} {:04X}:{:04X}：{}",
                    f.name,
                    ids.0,
                    ids.1,
                    describe_probe(&probe(&dev, f, ids), f, ids, known)
                ));
            }
        }
        out
    }

    fn apply(&mut self, ctx: &Ctx, key: &str, setting: &Setting) -> Result<(), ApplyError> {
        let (path, link, m) = self.paths.get(key).cloned().ok_or_else(|| ApplyError::Failed("找不到这个设备".into()))?;
        // 写入会存进键盘：型号没有的功能、这种连接下没实机验证过的写入，连设备都不打开
        allowed(m, link, setting)?;
        let dev = ctx.api.open_path(&path).map_err(|e| ApplyError::Stale(format!("打不开设备：{e}")))?;
        let f = m.family;
        let conn = Conn { dev: &dev, link, f };
        match setting {
            Setting::ReportRate(hz) => {
                let code = f.rates.iter().find(|(r, _)| r == hz).map(|(_, c)| *c);
                let code = code.ok_or_else(|| ApplyError::Failed(format!("不支持 {hz} Hz")))?;
                conn.write(&rate_payload(f, code))?;
                let mut last = None;
                let ok = conn.confirm(f.cmd.get_rate, |r| {
                    last = parse_report_rate(f, r);
                    last == Some(*hz)
                });
                if ok {
                    Ok(())
                } else {
                    Err(ApplyError::Failed(format!("写入后读回的回报率是 {last:?}，没有生效")))
                }
            }
            Setting::Effect(effect) => {
                let payload = light_payload(f, effect);
                conn.write(&payload)?;
                if conn.confirm(f.cmd.get_light, |r| light_matches(f, r, &payload)) {
                    Ok(())
                } else {
                    Err(ApplyError::Failed("写入后读回的灯效不对，没有生效".into()))
                }
            }
            Setting::CustomLight { slot, brightness } => {
                let slots = m.features.key_colors.map_or(0, |k| k.slots);
                let max = f.light.max_brightness;
                if *slot >= slots || *brightness > max {
                    return Err(ApplyError::Failed(format!("没有第 {} 套，或亮度超出 0–{max}", slot + 1)));
                }
                let payload = picture_light_payload(f, *slot, *brightness);
                conn.write(&payload)?;
                if conn.confirm(f.cmd.get_light, |r| light_matches(f, r, &payload)) {
                    Ok(())
                } else {
                    Err(ApplyError::Failed("写入后读回的灯效不对，没有生效".into()))
                }
            }
            Setting::KeyColors { slot, colors } => {
                let k = m.features.key_colors.ok_or_else(|| ApplyError::Failed("这个键盘没有单键灯光".into()))?;
                // 先全部换算成矩阵序号，有一个不认识就一个都不写
                let changes = colors
                    .iter()
                    .map(|c| matrix_index(k.matrix, c.code).map(|i| (i, c.rgb)))
                    .collect::<Option<Vec<_>>>()
                    .ok_or_else(|| ApplyError::Failed("有不认识的按键".into()))?;
                let cache_key = (key.to_string(), *slot);
                let mut cached = self.pictures.remove(&cache_key);
                let result = conn.write_key_colors(*slot, &changes, &mut cached);
                if result.is_ok()
                    && let Some(p) = cached
                {
                    self.pictures.insert(cache_key, p);
                }
                result
            }
            Setting::Dpi(_) => Err(ApplyError::Failed("键盘没有 DPI".into())),
        }
    }

    fn key_colors(&mut self, ctx: &Ctx, key: &str, slot: u8) -> Result<Vec<KeyColor>, ApplyError> {
        let (path, link, m) = self.paths.get(key).cloned().ok_or_else(|| ApplyError::Failed("找不到这个设备".into()))?;
        let k = m.features.key_colors.ok_or_else(|| ApplyError::Failed("这个键盘没有单键灯光".into()))?;
        let dev = ctx.api.open_path(&path).map_err(|e| ApplyError::Stale(format!("打不开设备：{e}")))?;
        let f = m.family;
        let conn = Conn { dev: &dev, link, f };
        // 读颜色图读的是灯效里当前选中的那一套：先确认选中的就是要读的这一套
        let light = conn.read(f.cmd.get_light).ok_or_else(|| ApplyError::Failed("读不到当前灯效".into()))?;
        if picture_slot(f, &light) != Some(slot) {
            return Err(ApplyError::Failed(format!("键盘当前不是自定义灯色第 {} 套，先切过去再读", slot + 1)));
        }
        let picture = conn.read_picture().ok_or_else(|| ApplyError::Failed("读自定义灯色失败".into()))?;
        let colors = picture_colors(k.matrix, &picture);
        self.pictures.insert((key.to_string(), slot), picture);
        Ok(colors)
    }
}

impl Rongyuan {
    /// 认出型号后读一轮：型号有的功能才读。
    fn describe(&mut self, conn: &Conn, m: &'static Model, ids: (u16, u16), key: String, path: &CStr) -> DeviceInfo {
        let f = conn.f;
        let mut d = DeviceInfo::basic("rongyuan", key.clone(), m.name.into(), Kind::Keyboard);
        d.model = m.model.into();
        d.brand = m.brand.into();
        (d.conn, d.source) = match conn.link {
            Link::Wired => ("USB".into(), "容源协议（有线）".into()),
            Link::Dongle => ("2.4G 接收器".into(), "容源协议（2.4G 接收器）".into()),
        };
        d.vid = Some(ids.0);
        d.pid = Some(ids.1);
        // 型号有、但这种连接下没验证过写入的功能：回报率只显示读数，灯效和单键灯色不给控件
        let tested = m.features.tested(conn.link);
        d.unverified = unverified(m, conn.link);
        if m.features.battery && tested.battery == models::Tested::No {
            d.source += "，电量读数未实机验证";
        }
        if m.features.battery {
            d.battery = conn.read(f.cmd.battery).and_then(|r| parse_battery(f, &r));
        }
        if m.features.report_rate {
            d.rate = conn.read(f.cmd.get_rate).and_then(|r| parse_report_rate(f, &r)).map(|hz| Rate {
                current: hz,
                choices: f.rates.iter().rev().map(|(hz, _)| *hz).collect(),
                writable: tested.report_rate.can_write(),
            });
        }
        // 灯效每轮读一次：单键灯色要知道在不在用、用哪一套；灯效能写时也报当前灯效（界面不用靠上次存的）
        let wants_light = m.features.effects && tested.effects.can_write();
        let key_colors = m.features.key_colors.filter(|_| tested.key_colors.can_write());
        let light = if wants_light || key_colors.is_some() { conn.read(f.cmd.get_light) } else { None };
        if let Some(k) = key_colors {
            d.key_lighting = Some(key_lighting(f, &k, light.as_deref()));
        }
        if wants_light {
            d.effect = light.as_deref().and_then(|r| parse_light(f, r));
        }
        if m.features.effects && tested.effects.can_write() {
            // 整个键盘当成一个灯区，支持关、常亮、呼吸、循环
            let effects = [EFFECT_OFF, EFFECT_STATIC, EFFECT_BREATHE, EFFECT_CYCLE];
            d.zones = vec![LedZone {
                zone: 0,
                location: 0,
                effects: effects.iter().enumerate().map(|(i, id)| ZoneEffect { index: i as u8, id: *id }).collect(),
            }];
        }
        // 这个 key 换了连接（有线和 2.4G 之间切换，或者换成了另一把同型号的）：缓存的颜色图可能不是这把的，扔掉，
        // 下次大批量改色时重新读
        if self.paths.get(&key).is_some_and(|(p, _, _)| p.as_c_str() != path) {
            self.pictures.retain(|(k, _), _| *k != key);
        }
        self.paths.insert(key, (path.to_owned(), conn.link, m));
        d
    }
}

/// 这条设置能不能写：型号要有这项功能，而且在这种连接下实机验证过写入。
fn allowed(m: &Model, link: Link, setting: &Setting) -> Result<(), ApplyError> {
    let f = &m.features;
    let t = f.tested(link);
    let (has, tested, what) = match setting {
        Setting::ReportRate(_) => (f.report_rate, t.report_rate, "改回报率"),
        Setting::Effect(_) => (f.effects, t.effects, "改灯效"),
        Setting::CustomLight { .. } | Setting::KeyColors { .. } => (f.key_colors.is_some(), t.key_colors, "改单键灯色"),
        Setting::Dpi(_) => return Err(ApplyError::Failed("键盘没有 DPI".into())),
    };
    if !has {
        Err(ApplyError::Failed(format!("{} 不支持{what}", m.name)))
    } else if !tested.can_write() {
        Err(ApplyError::Failed(format!("{} 在{}下还没实机验证过{what}，暂时不开放", m.name, link_name(link))))
    } else {
        Ok(())
    }
}

fn link_name(link: Link) -> &'static str {
    match link {
        Link::Wired => "有线连接",
        Link::Dongle => "2.4G 接收器",
    }
}

/// 型号有、但这种连接下没实机验证过写入的功能名。
fn unverified(m: &Model, link: Link) -> Vec<String> {
    let t = m.features.tested(link);
    let f = &m.features;
    [(f.report_rate, t.report_rate, "回报率"), (f.effects, t.effects, "灯效"), (f.key_colors.is_some(), t.key_colors, "单键灯色")]
        .into_iter()
        .filter(|(has, tested, _)| *has && !tested.can_write())
        .map(|(_, _, name)| name.to_string())
        .collect()
}

/// 这一轮有没有经接收器问键盘的设备 ID，问了有没有回应。
#[derive(Clone, Copy)]
enum Asked {
    /// 没问：键盘不在线，或者读不到接收器状态
    No,
    /// 接收器报键盘在线，但查询没有回应（经 0xFC 取回来全是 0）
    Unanswered,
    /// 有回应，型号表里认得就带上型号
    Answered(Option<&'static Model>),
}

/// 一个接收器这一轮的结论。
#[derive(Clone, Copy)]
enum Receiver {
    /// 正常，或者还说不准
    Fine,
    /// 一直不回应；带上之前在它上面认出过的型号
    Silent(Option<&'static Model>),
}

/// 一个接收器上，键盘连续多少轮没有回应查询。
///
/// 2026-12-29 实测过一次：接收器连着插了 6 天后，0xF7 状态照常（在线、电量会更新），键盘也能打字，但 0x8F、0x83、
/// 0x84、0x87 取回来全是 0；只开关键盘没有恢复，重新插拔接收器马上恢复。根因不明。
/// 这个接收器 ID 多家共用，不回应也可能只是别的方案的键盘，所以要记住它上面认出过什么。
#[derive(Default)]
struct Silence {
    /// 接收器插上以后，在它上面认出过的型号
    known: Option<&'static Model>,
    rounds: u32,
    since: Option<Instant>,
}

impl Silence {
    /// 记下这一轮的结果。键盘睡着的那几轮没有问过，不算数也不清零：睡一觉不会让卡住的接收器恢复。
    fn note(&mut self, asked: Asked, now: Instant) -> Receiver {
        match asked {
            Asked::No => Receiver::Fine,
            Asked::Answered(m) => {
                // 认不得的回应不抹掉认出过的型号：和 Keydous 的服务撞上时，偶尔会读到别的回复
                *self = Silence { known: m.or(self.known), ..Default::default() };
                Receiver::Fine
            }
            Asked::Unanswered => {
                self.rounds += 1;
                let since = *self.since.get_or_insert(now);
                if self.rounds >= SILENT_ROUNDS && now.duration_since(since) >= SILENT_FOR {
                    Receiver::Silent(self.known)
                } else {
                    Receiver::Fine
                }
            }
        }
    }
}

/// 这一轮要给用户的提示。提示按 VID/PID 附到卡片上，所以插着几个同样 ID 的接收器时，
/// 只有它们都不回应才提示，免得附到正常的那张卡片上。
fn silence_notices(receivers: &[((u16, u16), Receiver)]) -> Vec<IdNotice> {
    let mut out: Vec<IdNotice> = Vec::new();
    for (ids, _) in receivers {
        if out.iter().any(|(i, _)| i == ids) {
            continue;
        }
        let silent: Option<Vec<_>> = receivers
            .iter()
            .filter(|(i, _)| i == ids)
            .map(|(_, r)| match r {
                Receiver::Silent(known) => Some(*known),
                Receiver::Fine => None,
            })
            .collect();
        let Some(known) = silent else { continue };
        // 几个接收器都不回应时，都认出过同一个型号才说得肯定
        let same = known[0].filter(|m| known.iter().all(|k| k.is_some_and(|k| k.id == m.id)));
        out.push((*ids, silence_notice(*ids, same)));
    }
    out
}

/// 提示的文字：在这个接收器上认出过型号才说可能卡住了，否则说清楚也可能是不支持的键盘。
fn silence_notice(ids: (u16, u16), known: Option<&Model>) -> Notice {
    match known {
        Some(m) => Notice {
            short: Some("请重新插拔接收器".into()),
            text: format!(
                "接收器可能卡住了，请重新插拔接收器（只开关键盘不一定有用）。星枢在这个接收器上认出过 {} {}，\
                 现在接收器报告键盘在线，但键盘一直没有回应查询，所以读不到灯光和回报率。",
                m.brand, m.name
            ),
        },
        None => {
            let names: Vec<String> =
                MODELS.iter().filter(|m| m.dongles.contains(&ids)).map(|m| format!("{} {}", m.brand, m.name)).collect();
            Notice {
                short: None,
                text: format!(
                    "接收器报告键盘在线，但键盘一直没有回应型号查询，所以只能显示电量。这种接收器有多个品牌在用，\
                     可能是星枢还不支持的键盘；如果你用的是 {}，请重新插拔接收器试试。",
                    names.join("、")
                ),
            }
        }
    }
}

/// 一轮里认出来、还没给 key 的一把键盘。
struct Found {
    dev: HidDevice,
    link: Link,
    f: &'static Family,
    m: &'static Model,
    ids: (u16, u16),
    id: u32,
    /// 连接位置（见 [`place_of`]）
    place: String,
    path: CString,
}

/// 一条连到键盘的通道：打开的 HID 设备、连接方式和键盘的方案。
struct Conn<'a> {
    dev: &'a HidDevice,
    link: Link,
    f: &'static Family,
}

impl Conn<'_> {
    /// 发一条读命令，取回这条命令的回复（去掉报告 ID）。
    fn read(&self, cmd: u8) -> Option<Vec<u8>> {
        let (dev, f, t) = (self.dev, self.f, &self.f.timing);
        match self.link {
            Link::Wired => {
                dev.send_feature_report(&request(f, cmd)).ok()?;
                for _ in 0..t.tries {
                    std::thread::sleep(t.gap);
                    let mut r = [0u8; 65];
                    let n = dev.get_feature_report(&mut r).ok()?;
                    if n >= 9 && r[1] == cmd {
                        return Some(r[1..n].to_vec());
                    }
                }
                None
            }
            // Keydous 的服务每 2 秒也会问接收器一次状态，碰上了回复会对不上，重发几次
            Link::Dongle => (0..t.dongle_tries).find_map(|_| {
                dev.send_feature_report(&request(f, cmd)).ok()?;
                std::thread::sleep(t.forward_wait);
                dev.send_feature_report(&fetch(f)).ok()?;
                std::thread::sleep(t.fetch_wait);
                let mut r = [0u8; 65];
                let n = dev.get_feature_report(&mut r).ok()?;
                (n >= 9 && reply_matches(f, cmd, &r[1..n])).then(|| r[1..n].to_vec())
            }),
        }
    }

    /// 发一条读命令，原样取回回复（不核对回显，给颜色图这种不带回显的回复用）。
    fn raw_read(&self, payload: &[u8]) -> Option<Vec<u8>> {
        let t = &self.f.timing;
        self.dev.send_feature_report(&frame(payload, self.f.checksum_at)).ok()?;
        match self.link {
            Link::Wired => std::thread::sleep(t.gap),
            Link::Dongle => {
                std::thread::sleep(t.forward_wait);
                self.dev.send_feature_report(&fetch(self.f)).ok()?;
                std::thread::sleep(t.fetch_wait);
            }
        }
        let mut r = [0u8; 65];
        let n = self.dev.get_feature_report(&mut r).ok()?;
        (n >= 65).then(|| r[1..n].to_vec())
    }

    /// 发一条已经拼好的写命令，等键盘存好。经接收器时接收器会转发，不用取回复（Keydous 也不取）。
    fn write(&self, report: &[u8; 65]) -> Result<(), ApplyError> {
        self.dev.send_feature_report(report).map_err(|e| ApplyError::Failed(format!("写入失败：{e}")))?;
        std::thread::sleep(self.f.timing.settle);
        Ok(())
    }

    /// 写完后反复读，直到读到写入的值，最多等 `confirm_within`。改回报率时键盘要重新调整连接，
    /// Keydous 也是等 1 秒才继续；刚写完立刻经接收器读会读到全 0（2026-12-03 实测，100 ms 后就正常）。
    fn confirm(&self, cmd: u8, mut ok: impl FnMut(&[u8]) -> bool) -> bool {
        let end = Instant::now() + self.f.timing.confirm_within;
        while Instant::now() < end {
            if self.read(cmd).is_some_and(|r| ok(&r)) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }

    /// 读当前那一套的整张颜色图。
    fn read_picture(&self) -> Option<Vec<u8>> {
        let mut picture = Vec::with_capacity(self.f.picture.len());
        for chunk in 0..self.f.picture.read_chunks {
            picture.extend(self.read_picture_chunk(chunk)?);
        }
        Some(picture)
    }

    /// 读颜色图的一块（64 字节）。回复不带命令回显，经接收器时第 0 字节偶尔会被清成 0（2026-12-04 实测）：
    /// 读 3 次，其余 63 字节一致才收，第 0 字节取几次里最大的那个。
    fn read_picture_chunk(&self, chunk: u8) -> Option<Vec<u8>> {
        let cmd = self.f.cmd.get_picture;
        for _ in 0..4 {
            let reads: Vec<Vec<u8>> = (0..3).filter_map(|_| self.raw_read(&[cmd, 0, chunk])).collect();
            if reads.len() == 3 && reads.iter().all(|r| r.len() >= 64 && r[1..64] == reads[0][1..64]) {
                let mut c = reads[0][..64].to_vec();
                c[0] = reads.iter().map(|r| r[0]).max().unwrap_or(0);
                return Some(c);
            }
        }
        None
    }

    fn write_picture(&self, picture: &[u8]) -> Result<(), ApplyError> {
        let t = &self.f.timing;
        let gap = if self.link == Link::Dongle { t.picture_gap_dongle } else { t.picture_gap_wired };
        for b in picture_payloads(self.f, picture) {
            self.dev.send_feature_report(&b).map_err(|e| ApplyError::Failed(format!("写入失败：{e}")))?;
            std::thread::sleep(gap);
        }
        Ok(())
    }

    /// 整张写完后核对（见 [`picture_check`]）。读不对的块隔 150 ms 再读，最多读 4 次。
    fn verify_picture(&self, expected: &[u8]) -> bool {
        let mut last = None;
        picture_check(expected, self.f.picture.read_chunks, 4, |c| {
            if last.replace(c) == Some(c) {
                std::thread::sleep(Duration::from_millis(150));
            }
            self.raw_read(&[self.f.cmd.get_picture, 0, c])
        })
    }

    /// 只有当前槽位可读回核对，必须先确认槽位再写入。
    fn write_key_colors(&self, slot: u8, changes: &[(u8, [u8; 3])], cache: &mut Option<Vec<u8>>) -> Result<(), ApplyError> {
        let f = self.f;
        require_active_slot(f, self.read(f.cmd.get_light).as_deref(), slot)?;
        let fail = |m: &str| ApplyError::Failed(m.into());
        if changes.len() > BULK_KEYS {
            let mut picture = match cache.take() {
                Some(p) => p,
                None => self.read_picture().ok_or_else(|| fail("读自定义灯色失败"))?,
            };
            apply_changes(&mut picture, changes);
            for _ in 0..2 {
                self.write_picture(&picture)?;
                std::thread::sleep(f.timing.settle);
                if self.verify_picture(&picture) {
                    *cache = Some(picture);
                    return Ok(());
                }
            }
            return Err(fail("整张写入后读回的颜色不对"));
        }
        let gap = if self.link == Link::Dongle { f.timing.key_gap_dongle } else { f.timing.key_gap_wired };
        let mut todo: Vec<(u8, [u8; 3])> = changes.to_vec();
        for _ in 0..3 {
            for &(i, rgb) in &todo {
                self.dev
                    .send_feature_report(&key_color_payload(f, slot, i, rgb))
                    .map_err(|e| ApplyError::Failed(format!("写入失败：{e}")))?;
                std::thread::sleep(gap);
            }
            // 只读回改到的那几块。键盘要过一会儿才生效（有线约 200–300 ms 后才读得到新颜色，2026-12-05 实测），
            // 所以在 confirm_within 内反复读，读不到才重写
            let deadline = Instant::now() + f.timing.confirm_within;
            loop {
                let chunks = changed_chunks(&todo);
                let mut read_back = vec![0u8; f.picture.len()];
                for c in chunks {
                    let data = self.raw_read(&[f.cmd.get_picture, 0, c]).ok_or_else(|| fail("读回核对失败"))?;
                    read_back[c as usize * 64..c as usize * 64 + 64].copy_from_slice(&data[..64]);
                }
                todo.retain(|&(i, rgb)| !pixel_matches(&read_back, i, rgb));
                if todo.is_empty() || Instant::now() >= deadline {
                    break;
                }
                std::thread::sleep(f.timing.verify_gap);
            }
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
}

/// 诊断查询的结果。
#[derive(Debug, PartialEq)]
enum Probe {
    /// 问到了设备 ID：经哪种连接、回复的前 8 字节
    Id(Link, u32, Vec<u8>),
    /// 接收器回了状态，但键盘不在线
    Asleep,
    /// 接收器报键盘在线，但键盘没有回应
    Silent,
    NoReply,
}

/// 问一次设备 ID。型号表里有这个 VID/PID 就按表里的连接方式问；没有就先按有线问，问不到再按接收器问
/// （先问接收器状态，键盘在线才转发）。只发读命令（设备信息、接收器状态、取回复）。
fn probe(dev: &HidDevice, f: &'static Family, ids: (u16, u16)) -> Probe {
    let known: Vec<Link> =
        models::candidates(MODELS, ids).into_iter().filter(|(_, g)| g.name == f.name).map(|(l, _)| l).collect();
    let links = if known.is_empty() { vec![Link::Wired, Link::Dongle] } else { known };
    let (mut asleep, mut silent) = (false, false);
    for link in links {
        if link == Link::Dongle {
            match dongle_status(dev, f) {
                Some(true) => {}
                Some(false) => {
                    asleep = true;
                    continue;
                }
                None => continue,
            }
        }
        let conn = Conn { dev, link, f };
        if let Some(r) = conn.read(f.cmd.info)
            && let Some(id) = parse_device_id(f, &r)
        {
            return Probe::Id(link, id, r.iter().take(8).copied().collect());
        }
        silent |= link == Link::Dongle;
    }
    if silent {
        Probe::Silent
    } else if asleep {
        Probe::Asleep
    } else {
        Probe::NoReply
    }
}

/// 诊断结果写成一行字：设备 ID、连接方式、回复原文，以及型号表认不认得。
/// `recognized` 是这次运行里在这个接收器上认出过的型号。
fn describe_probe(p: &Probe, f: &Family, ids: (u16, u16), recognized: Option<&Model>) -> String {
    match p {
        Probe::Asleep => "是接收器，但键盘不在线（唤醒键盘后再复制一次）".into(),
        Probe::Silent => {
            let why = match recognized {
                Some(m) => format!("之前在它上面认出过 {} {}，接收器可能卡住了", m.brand, m.name),
                None => "可能不是这个方案，也可能是接收器卡住了".into(),
            };
            format!("接收器报告键盘在线，但键盘没有回应设备信息查询（{why}；重新插拔接收器后再复制一次）")
        }
        Probe::NoReply => "没有回应设备信息查询（可能不是这个方案）".into(),
        Probe::Id(link, id, raw) => {
            let via = if *link == Link::Wired { "有线" } else { "接收器" };
            let hex: Vec<String> = raw.iter().map(|b| format!("{b:02X}")).collect();
            let known = match models::find(MODELS, f, *link, ids, *id) {
                Some(m) => format!("{} {}，已支持", m.brand, m.name),
                None => match MODELS.iter().find(|m| m.id == *id && m.family.name == f.name) {
                    Some(m) => format!("型号表里是 {} {}，但没有登记这个 VID/PID", m.brand, m.name),
                    None => "型号表里还没有".into(),
                },
            };
            format!("{via}，设备 ID {id}（{known}）；回复 {}", hex.join(" "))
        }
    }
}

/// 问接收器键盘在不在线（只问接收器，不转发给键盘）。读不到状态返回 None。
fn dongle_status(dev: &HidDevice, f: &Family) -> Option<bool> {
    dev.send_feature_report(&request(f, f.cmd.dongle_status)).ok()?;
    std::thread::sleep(f.timing.gap);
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

fn require_active_slot(f: &Family, light: Option<&[u8]>, slot: u8) -> Result<(), ApplyError> {
    let light = light.filter(|r| r.len() > 4).ok_or_else(|| ApplyError::Failed("无法确认当前灯光槽位，未写入，请重试".into()))?;
    if picture_slot(f, light) != Some(slot) {
        return Err(ApplyError::Failed(format!("请先切换至自定义灯色第 {} 套再写入", u16::from(slot) + 1)));
    }
    Ok(())
}

// 每个键有连续三个字节，可能分属相邻两块。
fn changed_chunks(changes: &[(u8, [u8; 3])]) -> Vec<u8> {
    let mut chunks = Vec::new();
    for &(i, _) in changes {
        let start = usize::from(i) * 3;
        chunks.extend((start / 64) as u8..=((start + 2) / 64) as u8);
    }
    chunks.sort_unstable();
    chunks.dedup();
    chunks
}

/// 读回的某个键是不是写入的颜色。经接收器时每块第 0 字节偶尔被清成 0：落在块首、读到 0 的那个字节不算数。
fn pixel_matches(read_back: &[u8], index: u8, rgb: [u8; 3]) -> bool {
    (0..3).all(|j| {
        let at = index as usize * 3 + j;
        let got = read_back.get(at).copied().unwrap_or(0);
        got == rgb[j] || (at.is_multiple_of(64) && got == 0)
    })
}

/// 整张颜色图写完后的核对：逐块用 `read` 读回来比，读不对的块再读，最多读 `tries` 次，读对了就算这块过。
/// 第 0 字节经接收器偶尔会被清成 0，不算不对。经接收器刚写完立刻读，会整块读到全 0（2026-12-06 实测），
/// 所以不能读一次就下结论。
fn picture_check(expected: &[u8], chunks: u8, tries: u32, mut read: impl FnMut(u8) -> Option<Vec<u8>>) -> bool {
    (0..chunks).all(|c| {
        let want = &expected[c as usize * 64..c as usize * 64 + 64];
        (0..tries).any(|_| {
            read(c).is_some_and(|got| got.len() >= 64 && got[1..64] == want[1..64] && (got[0] == want[0] || got[0] == 0))
        })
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

/// 整张写当前那一套：每块 [命令, 0, 长度低, 长度高, 块号, 0, 0] 加校验，数据紧跟在校验后面。
fn picture_payloads(f: &Family, picture: &[u8]) -> Vec<[u8; 65]> {
    let len = (f.picture.len() as u16).to_le_bytes();
    let data_at = f.checksum_at + 2;
    (0..f.picture.write_chunks)
        .map(|c| {
            let mut b = frame(&[f.cmd.set_picture, 0, len[0], len[1], c as u8], f.checksum_at);
            for (j, slot) in b[data_at..data_at + f.picture.write_chunk].iter_mut().enumerate() {
                *slot = picture.get(c * f.picture.write_chunk + j).copied().unwrap_or(0);
            }
            b
        })
        .collect()
}

/// 当前灯效（灯效读命令的回复）→ 单键灯光状态。读不到灯效时按「没在用自定义灯色」处理。
fn key_lighting(f: &Family, k: &KeyColors, light: Option<&[u8]>) -> KeyLighting {
    let (active, slot, brightness) = match light.and_then(|r| picture_slot(f, r).map(|s| (s, r[3]))) {
        Some((slot, bright)) => (true, slot, bright.min(f.light.max_brightness)),
        None => (false, 0, 2),
    };
    KeyLighting {
        layout: k.layout.into(),
        slots: k.slots,
        active,
        slot: slot.min(k.slots.saturating_sub(1)),
        brightness,
        matrix: k.matrix.iter().map(|&m| ui_code(m)).collect(),
        grid_rows: k.grid_rows,
    }
}

/// 灯效回复里，如果是自定义灯色，返回第几套（选项字节高 4 位）。
fn picture_slot(f: &Family, light: &[u8]) -> Option<u8> {
    (light.len() > 4 && light[1] == f.light.picture).then(|| light[4] >> 4)
}

/// 切到自定义灯色第 `slot` 套（RGB 和速度照 Keydous 填）。
fn picture_light_payload(f: &Family, slot: u8, brightness: u8) -> [u8; 65] {
    let l = &f.light;
    let [r, g, b] = l.picture_rgb;
    frame(&[f.cmd.set_light, l.picture, l.max_speed, brightness, slot << 4, r, g, b], f.light_checksum_at)
}

/// 改一个键的颜色：[命令, 第几套, 矩阵序号, 0…] 加校验，RGB 紧跟在校验后面（2026-12-04 实测）。
fn key_color_payload(f: &Family, slot: u8, index: u8, rgb: [u8; 3]) -> [u8; 65] {
    let mut b = frame(&[f.cmd.set_key_color, slot, index], f.checksum_at);
    b[f.checksum_at + 2..f.checksum_at + 5].copy_from_slice(&rgb);
    b
}

/// 界面键码 → 矩阵序号：普通键找 `[0, 0, 键码, 0]`，特殊键按 4 字节编码找。
fn matrix_index(matrix: &[u32], code: u32) -> Option<u8> {
    let target = if code <= 0xFF { code << 8 } else { code };
    (target != 0).then(|| matrix.iter().position(|&m| m == target)).flatten().map(|i| i as u8)
}

/// 整张颜色图 → 每个键的颜色（空位不返回）。
fn picture_colors(matrix: &[u32], picture: &[u8]) -> Vec<KeyColor> {
    matrix
        .iter()
        .enumerate()
        .filter(|(_, m)| **m != 0)
        .filter_map(|(i, &m)| {
            let rgb = picture.get(i * 3..i * 3 + 3)?;
            Some(KeyColor { code: ui_code(m), rgb: [rgb[0], rgb[1], rgb[2]] })
        })
        .collect()
}

/// 矩阵里的键 → 界面用的键码：普通键 `[0, 0, 键码, 0]` 换回 HID 键码，特殊键保持 4 字节编码。
fn ui_code(m: u32) -> u32 {
    if m & 0xFFFF_00FF == 0 { m >> 8 } else { m }
}

/// 同一把键盘不管有线还是 2.4G，key 都一样，界面上就是同一张卡片。
fn device_key(id: u32) -> String {
    format!("rongyuan:{id}")
}

/// 一个连接的位置：有序列号用序列号，没有就用 HID 路径（插在同一个口上不变）。
fn place_of(serial: Option<&str>, path: &CStr) -> String {
    match serial.filter(|s| !s.is_empty()) {
        Some(s) => format!("sn:{s}"),
        None => format!("path:{}", path.to_string_lossy()),
    }
}

/// 给同一轮、同一种连接认出来的几把键盘一起选 key：`found` 是每把的 (设备 ID, 位置, 这个位置上次用的 key)，
/// `taken` 是这一轮已经给出去的。上次用过 key 的位置先拿回自己的（没被占的话），新来的再用 [`key_for`] 选，
/// 所以先插着的那把不会因为枚举顺序把 key 让给新插上的同型号。
fn assign_keys(found: &[(u32, &str, Option<&str>)], taken: &[String]) -> Vec<String> {
    let mut taken = taken.to_vec();
    let mut keys: Vec<Option<String>> = vec![None; found.len()];
    for (i, (_, _, last)) in found.iter().enumerate() {
        if let Some(k) = last.filter(|k| !taken.iter().any(|t| t == k)) {
            taken.push(k.to_string());
            keys[i] = Some(k.to_string());
        }
    }
    for (i, (id, place, _)) in found.iter().enumerate() {
        if keys[i].is_none() {
            let refs: Vec<&str> = taken.iter().map(String::as_str).collect();
            let k = key_for(*id, place, None, &refs);
            taken.push(k.clone());
            keys[i] = Some(k);
        }
    }
    keys.into_iter().flatten().collect()
}

/// 给这一轮读到的键盘选 key。`last` 是这个位置上次用的 key，`taken` 是这一轮已经给出去的。
/// * 上次用过、这一轮还没被占：接着用，两把同型号的不会互换卡片；
/// * 否则用 `rongyuan:{id}`：只有一把时永远是它，改过的名字、图片和灯色备份都不丢；
/// * 被占了（同一轮第二把）：`rongyuan:{id}#{位置的短哈希}`。
fn key_for(id: u32, place: &str, last: Option<&str>, taken: &[&str]) -> String {
    if let Some(last) = last.filter(|k| !taken.contains(k)) {
        return last.to_string();
    }
    let base = device_key(id);
    if !taken.contains(&base.as_str()) {
        return base;
    }
    let mut key = format!("{base}#{}", crate::model::short_hash(place));
    // 极少见：哈希也撞了
    while taken.contains(&key.as_str()) {
        key.push('+');
    }
    key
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

/// 读命令：只有命令字节和配置档 0。
fn request(f: &Family, cmd: u8) -> [u8; 65] {
    frame(&[cmd], f.checksum_at)
}

/// 接收器的「取回复」：全 0、不带校验（照 Keydous 的发法）。
fn fetch(f: &Family) -> [u8; 65] {
    let mut b = [0u8; 65];
    b[1] = f.cmd.dongle_fetch;
    b
}

/// 回复是不是这条命令的：一般回显命令；设备信息经接收器时命令字节是 0，交给设备 ID 核对。
/// 全 0 的回复不算：经接收器时，键盘还没回复（例如刚写完）接收器会给全 0。
fn reply_matches(f: &Family, cmd: u8, r: &[u8]) -> bool {
    let empty = r.iter().take(8).all(|&b| b == 0);
    !empty && (r.first() == Some(&cmd) || (cmd == f.cmd.info && r.first() == Some(&0)))
}

fn rate_payload(f: &Family, code: u8) -> [u8; 65] {
    frame(&[f.cmd.set_rate, 0, code], f.checksum_at)
}

/// 呼吸、循环的周期（毫秒）→ 键盘的速度档（0 最慢，最快不超过方案的 max_speed）。
fn speed_of(f: &Family, period_ms: u16) -> u8 {
    let s = match period_ms {
        7000.. => 0,
        5000..=6999 => 1,
        3500..=4999 => 2,
        2000..=3499 => 3,
        _ => 4,
    };
    s.min(f.light.max_speed)
}

/// 强度 1–100（0 表示 100）→ 亮度档 1–max_brightness。
fn brightness_of(f: &Family, intensity: u8) -> u8 {
    let max = f.light.max_brightness;
    if intensity == 0 { max } else { (u16::from(intensity.min(100)) * u16::from(max)).div_ceil(100).max(1) as u8 }
}

/// 灯效 → 写命令。常亮的亮度已经由界面按比例缩放进颜色里，所以亮度给满。
fn light_payload(f: &Family, effect: &Effect) -> [u8; 65] {
    let l = &f.light;
    let (mode, speed, bright, option, rgb) = match *effect {
        Effect::Off => (l.off, 0, 0, 0, [0; 3]),
        Effect::Static { rgb } => (l.static_, 0, l.max_brightness, l.option_rgb, rgb),
        Effect::Breathe { rgb, period_ms, intensity } => {
            (l.breathe, speed_of(f, period_ms), brightness_of(f, intensity), l.option_rgb, rgb)
        }
        Effect::Cycle { period_ms, intensity } => {
            (l.neon, speed_of(f, period_ms), brightness_of(f, intensity), l.option_rgb, [0; 3])
        }
    };
    let rgb = if rgb == [0xFF; 3] { l.white } else { rgb };
    frame(&[f.cmd.set_light, mode, l.max_speed - speed, bright, option, rgb[0], rgb[1], rgb[2]], f.light_checksum_at)
}

/// 读回的灯效（去掉报告 ID 的回包）和刚写的是否一致：模式、速度、亮度、选项、RGB 七个字节。
/// 写命令的报告里第 0 字节是报告 ID、第 1 字节是命令，参数从第 2 字节开始。
fn light_matches(f: &Family, reply: &[u8], written: &[u8; 65]) -> bool {
    reply.first() == Some(&f.cmd.get_light) && reply.get(1..8) == Some(&written[2..9])
}

/// 速度档（0 最慢）→ 周期（毫秒）：每一档取 [`speed_of`] 换算回同一档的代表值。
const PERIOD_OF_SPEED: [u16; 5] = [8000, 6000, 4000, 2500, 1500];

/// 读回的灯效（0x87 回包）→ 灯效；自定义灯色和不认识的模式返回 None。和 [`light_payload`] 互逆：
/// 周期、强度按档位取代表值，Keydous 的「纯白」换回纯白。
fn parse_light(f: &Family, r: &[u8]) -> Option<Effect> {
    let l = &f.light;
    if r.first() != Some(&f.cmd.get_light) || r.len() < 8 {
        return None;
    }
    let (mode, speed_byte, bright) = (r[1], r[2], r[3]);
    let rgb = [r[5], r[6], r[7]];
    let rgb = if rgb == l.white { [0xFF; 3] } else { rgb };
    let speed = l.max_speed.saturating_sub(speed_byte).min(4);
    let period_ms = PERIOD_OF_SPEED[speed as usize];
    let intensity = (u16::from(bright.min(l.max_brightness)) * 100 / u16::from(l.max_brightness.max(1))) as u8;
    match mode {
        m if m == l.off => Some(Effect::Off),
        m if m == l.static_ => Some(Effect::Static { rgb }),
        m if m == l.breathe => Some(Effect::Breathe { rgb, period_ms, intensity }),
        m if m == l.neon => Some(Effect::Cycle { period_ms, intensity }),
        _ => None,
    }
}

fn parse_device_id(f: &Family, r: &[u8]) -> Option<u32> {
    (r.len() >= 5 && reply_matches(f, f.cmd.info, r)).then(|| u32::from_le_bytes([r[1], r[2], r[3], r[4]]))
}

fn parse_battery(f: &Family, r: &[u8]) -> Option<Battery> {
    let percent = *r.get(1).filter(|_| r[0] == f.cmd.battery).filter(|p| (1..=100).contains(*p))?;
    // 第 2 字节：插着线时是 1，拔了线是 0（2026-12-02 / 03 实测）
    let state = match r.get(2) {
        Some(1) => ChargeState::Charging,
        Some(0) => ChargeState::Discharging,
        _ => ChargeState::Unknown,
    };
    Some(Battery { percent: Some(percent), level: None, state, millivolts: None })
}

fn parse_report_rate(f: &Family, r: &[u8]) -> Option<u16> {
    if r.first() != Some(&f.cmd.get_rate) {
        return None;
    }
    let code = *r.get(2)?;
    f.rates.iter().find(|(_, c)| *c == code).map(|(hz, _)| *hz)
}

#[cfg(test)]
mod tests {
    use super::family::YC500;
    use super::*;

    #[test]
    fn verify_every_chunk_of_each_rgb_triplet() {
        let d = matrix_index(nj98_keys().matrix, 7).unwrap();
        assert_eq!(d, 21);
        assert_eq!(changed_chunks(&[(d, [0, 0, 255])]), [0, 1]);
        assert_eq!(changed_chunks(&[(42, [0; 3]), (43, [0; 3])]), [1, 2]);
        assert_eq!(changed_chunks(&[(20, [0; 3])]), [0]);
    }

    #[test]
    fn writes_require_a_confirmed_active_slot() {
        let light = reply(&[0x87, 0x0D, 0x04, 0x02, 0x10]);
        assert!(require_active_slot(F, None, 1).is_err());
        assert!(require_active_slot(F, Some(&light[..4]), 1).is_err());
        assert!(require_active_slot(F, Some(&light), 0).is_err());
        assert!(require_active_slot(F, Some(&light), 1).is_ok());
    }

    const F: &Family = &YC500;

    /// 把实机抓到的回包（去掉报告 ID）补齐成 64 字节。
    fn reply(bytes: &[u8]) -> Vec<u8> {
        let mut v = bytes.to_vec();
        v.resize(64, 0);
        v
    }

    fn nj98_keys() -> KeyColors {
        MODELS.iter().find(|m| m.id == 1021).and_then(|m| m.features.key_colors).unwrap()
    }

    fn nj98_matrix() -> &'static [u32] {
        nj98_keys().matrix
    }

    #[test]
    fn requests_carry_the_checksum() {
        // 和现在读接收器电量的 F7 一样：00 F7 00 00 00 00 00 00 08
        let f7 = request(F, 0xF7);
        assert_eq!(&f7[..9], &[0x00, 0xF7, 0, 0, 0, 0, 0, 0, 0x08]);
        let r = request(F, F.cmd.info);
        assert_eq!((r[1], r[8]), (0x8F, 0xFF - 0x8F));
        assert_eq!(r.len(), 65);
    }

    #[test]
    fn parses_replies_captured_from_nj98() {
        // 2026-12-02 NJ98 有线实测
        assert_eq!(parse_device_id(F, &reply(&[0x8F, 0xFD, 0x03, 0x00, 0x00, 0, 0, 0x70])), Some(1021));
        let b = parse_battery(F, &reply(&[0x83, 0x52, 0x01, 0, 0, 0, 0, 0x7C])).unwrap();
        assert_eq!((b.percent, b.state), (Some(82), ChargeState::Charging));
        assert_eq!(parse_report_rate(F, &reply(&[0x84, 0x00, 0x01, 0, 0, 0, 0, 0x7B])), Some(1000));
    }

    #[test]
    fn parses_replies_through_the_receiver() {
        // 2026-12-03 经 2.4G 接收器实测：0x8F 的命令字节变成 0，其余和有线一样
        assert_eq!(parse_device_id(F, &reply(&[0x00, 0xFD, 0x03, 0x00, 0x00, 0x01, 0x00, 0x70])), Some(1021));
        let b = parse_battery(F, &reply(&[0x83, 0x5D, 0x00, 0, 0, 0, 0, 0x7C])).unwrap();
        assert_eq!((b.percent, b.state), (Some(93), ChargeState::Discharging));
        // 没发 0xFC 时读到的接收器状态不是设备信息：拼出来的「ID」不在型号表里
        let stale = reply(&[0x00, 0x5D, 0x00, 0x00, 0x01, 0x01, 0x01, 0x68]);
        assert!(parse_device_id(F, &stale).is_none_or(|id| MODELS.iter().all(|m| m.id != id)));
        // 刚写完时接收器给的全 0 回复不算，要重试
        assert!(!reply_matches(F, F.cmd.info, &reply(&[0; 8])));
        assert!(!reply_matches(F, F.cmd.get_light, &reply(&[0; 8])));
        // 取回复：全 0、不带校验
        assert_eq!(&fetch(F)[..9], &[0x00, 0xFC, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(device_key(1021), "rongyuan:1021");
    }

    #[test]
    fn two_keyboards_of_one_model_get_their_own_keys() {
        let (w, d) = (place_of(None, c"\\\\?\\hid#vid_3151&pid_4015"), place_of(Some(""), c"\\\\?\\hid#vid_3151&pid_4011"));
        assert_ne!(w, d);
        assert_eq!(place_of(Some("ABC"), c"x"), "sn:ABC");
        // 只有一把：不管从哪个口来，都是 rongyuan:1021
        assert_eq!(key_for(1021, &w, None, &[]), "rongyuan:1021");
        assert_eq!(key_for(1021, &d, Some("rongyuan:1021"), &[]), "rongyuan:1021");
        // 同一轮两把：第二把加位置的短哈希
        let second = key_for(1021, &d, Some("rongyuan:1021"), &["rongyuan:1021"]);
        assert!(second.starts_with("rongyuan:1021#") && second.len() == "rongyuan:1021#".len() + 8);
        // 第一把拔掉以后，第二把还用自己的 key，不换到第一把的卡片上
        assert_eq!(key_for(1021, &d, Some(&second), &[]), second);
        // 第一把插回来，接着用 rongyuan:1021
        assert_eq!(key_for(1021, &w, Some("rongyuan:1021"), &[&second]), "rongyuan:1021");
    }

    #[test]
    fn a_newly_plugged_keyboard_does_not_take_the_key_of_the_one_already_there() {
        let (a, b) = ("path:a", "path:b");
        // 只有 a：rongyuan:1021
        assert_eq!(assign_keys(&[(1021, a, None)], &[]), ["rongyuan:1021"]);
        // 同型号的 b 新插上，而且枚举时排在 a 前面：a 还是 rongyuan:1021，b 加短哈希
        let keys = assign_keys(&[(1021, b, None), (1021, a, Some("rongyuan:1021"))], &[]);
        assert_eq!(keys[1], "rongyuan:1021");
        assert!(keys[0].starts_with("rongyuan:1021#"));
        // 前一种连接这一轮已经用了 rongyuan:1021：上次用它的位置只能另选
        let keys = assign_keys(&[(1021, a, Some("rongyuan:1021"))], &["rongyuan:1021".to_string()]);
        assert!(keys[0].starts_with("rongyuan:1021#"));
    }

    #[test]
    fn receiver_status_says_whether_the_keyboard_is_on_air() {
        // 2026-12-03 键盘走 2.4G：00 5D 00 00 01 01 01 68；插着线时第 3 字节是 1
        assert_eq!(parse_dongle_status(&reply(&[0x00, 0x5D, 0x00, 0x00, 0x01, 0x01, 0x01, 0x68])), Some(true));
        assert_eq!(parse_dongle_status(&reply(&[0x00, 0x52, 0x00, 0x01, 0x01, 0x00, 0x01, 0x68])), Some(false));
        assert_eq!(parse_dongle_status(&reply(&[0x00, 0x52, 0x00, 0x00, 0x00, 0x00, 0x09])), None);
    }

    const DONGLE: (u16, u16) = (0x3151, 0x4011);

    fn silent(r: Receiver) -> bool {
        matches!(r, Receiver::Silent(_))
    }

    #[test]
    fn silence_is_reported_only_after_several_rounds() {
        let t0 = Instant::now();
        let at = |secs| t0 + Duration::from_secs(secs);
        let mut s = Silence::default();
        // 每 5 分钟读一轮：前两轮不说，第三轮才说
        assert!(!silent(s.note(Asked::Unanswered, at(0))));
        assert!(!silent(s.note(Asked::Unanswered, at(300))));
        assert!(silent(s.note(Asked::Unanswered, at(600))));
        // 键盘睡着的那一轮不说，也不清零：醒来还是不回应就接着说
        assert!(!silent(s.note(Asked::No, at(900))));
        assert!(silent(s.note(Asked::Unanswered, at(1200))));
        // 有回应就清零，重新数
        assert!(!silent(s.note(Asked::Answered(None), at(1500))));
        assert!(!silent(s.note(Asked::Unanswered, at(1800))));
        // 刚唤醒时连点几下刷新：轮数够了，时间不够，不说
        let mut s = Silence::default();
        assert!((0..8).all(|i| !silent(s.note(Asked::Unanswered, at(i)))));
        assert!(silent(s.note(Asked::Unanswered, at(10))));
    }

    #[test]
    fn silence_remembers_what_was_recognized() {
        let t0 = Instant::now();
        let mut s = Silence::default();
        s.note(Asked::Answered(Some(&MODELS[0])), t0);
        // 偶尔读到认不得的回复，不抹掉认出过的型号
        s.note(Asked::Answered(None), t0);
        let last = (0..3).map(|i| s.note(Asked::Unanswered, t0 + Duration::from_secs(300 * i))).last();
        assert!(matches!(last, Some(Receiver::Silent(Some(m))) if m.id == 1021));
    }

    #[test]
    fn notice_is_confident_only_when_the_receiver_had_a_known_keyboard() {
        let nj98 = Some(&MODELS[0]);
        let one = |r| silence_notices(&[(DONGLE, r)]);
        assert!(one(Receiver::Fine).is_empty());
        // 认出过 NJ98：直接说重新插拔，主页卡片上也有一句
        let known = one(Receiver::Silent(nj98));
        assert_eq!((known.len(), known[0].0), (1, DONGLE));
        assert!(known[0].1.text.starts_with("接收器可能卡住了，请重新插拔接收器"), "{}", known[0].1.text);
        assert!(known[0].1.text.contains("认出过 Keydous NJ98") && known[0].1.short.is_some());
        // 没认出过：可能只是别的牌子的键盘，不说接收器卡住了，也不占主页卡片
        let unknown = &one(Receiver::Silent(None))[0].1;
        assert!(unknown.text.contains("可能是星枢还不支持的键盘；如果你用的是 Keydous NJ98"), "{}", unknown.text);
        assert!(!unknown.text.contains("卡住") && unknown.short.is_none());
    }

    #[test]
    fn notice_is_held_back_when_it_could_land_on_a_healthy_keyboard() {
        // 提示按 VID/PID 附到卡片上：同样 ID 的另一个接收器正常时不提示
        let nj98 = Some(&MODELS[0]);
        assert!(silence_notices(&[(DONGLE, Receiver::Silent(nj98)), (DONGLE, Receiver::Fine)]).is_empty());
        // 两个都不回应：只有一条提示，认出过的型号不一致就用不肯定的说法
        let both = silence_notices(&[(DONGLE, Receiver::Silent(nj98)), (DONGLE, Receiver::Silent(None))]);
        assert_eq!(both.len(), 1);
        assert!(both[0].1.short.is_none());
        // 别的 ID 的接收器不受影响
        let other = silence_notices(&[(DONGLE, Receiver::Silent(nj98)), ((0x3151, 0x5000), Receiver::Fine)]);
        assert_eq!(other.iter().map(|(i, _)| *i).collect::<Vec<_>>(), [DONGLE]);
    }

    #[test]
    fn rejects_wrong_or_empty_replies() {
        // 回包没回显命令（例如还是上一条的回包）不算
        assert_eq!(parse_device_id(F, &reply(&[0x83, 0xFD, 0x03])), None);
        assert!(parse_battery(F, &reply(&[0x83, 0x00])).is_none());
        assert!(parse_battery(F, &reply(&[0x83, 0xC8])).is_none());
        assert_eq!(parse_report_rate(F, &reply(&[0x84, 0x00, 0x03])), None);
        assert!(MODELS.iter().any(|m| m.id == 1021 && m.model == "keydous:nj98"));
    }

    #[test]
    fn nj98_is_found_on_both_links() {
        // 有线 3151:4015、接收器 3151:4011，都是 yc500
        let wired = models::candidates(MODELS, (0x3151, 0x4015));
        assert_eq!(wired.iter().map(|(l, f)| (*l, f.name)).collect::<Vec<_>>(), vec![(Link::Wired, "yc500")]);
        let dongle = models::candidates(MODELS, (0x3151, 0x4011));
        assert_eq!(dongle.iter().map(|(l, f)| (*l, f.name)).collect::<Vec<_>>(), vec![(Link::Dongle, "yc500")]);
        assert_eq!(models::find(MODELS, F, Link::Wired, (0x3151, 0x4015), 1021).map(|m| m.name), Some("NJ98"));
        assert_eq!(models::find(MODELS, F, Link::Dongle, (0x3151, 0x4011), 1021).map(|m| m.name), Some("NJ98"));
    }

    #[test]
    fn probe_results_read_as_one_line() {
        let raw = vec![0x8F, 0xFD, 0x03, 0, 0, 0, 0, 0x70];
        let line = describe_probe(&Probe::Id(Link::Dongle, 1021, raw.clone()), &YC500, (0x3151, 0x4011), None);
        assert_eq!(line, "接收器，设备 ID 1021（Keydous NJ98，已支持）；回复 8F FD 03 00 00 00 00 70");
        // 认得设备 ID，但 VID/PID 不是表里的
        let line = describe_probe(&Probe::Id(Link::Wired, 1021, raw.clone()), &YC500, (0x3151, 0x5000), None);
        assert!(line.contains("型号表里是 Keydous NJ98，但没有登记这个 VID/PID"), "{line}");
        let line = describe_probe(&Probe::Id(Link::Wired, 4242, raw), &YC500, (0x3151, 0x5000), None);
        assert!(line.starts_with("有线，设备 ID 4242（型号表里还没有）"), "{line}");
        assert!(describe_probe(&Probe::Asleep, &YC500, (0x3151, 0x4011), None).contains("键盘不在线"));
        // 接收器报在线、键盘不回应：不能只说「可能不是这个方案」，要提醒重新插拔接收器
        let line = describe_probe(&Probe::Silent, &YC500, (0x3151, 0x4011), None);
        assert!(line.contains("可能不是这个方案，也可能是接收器卡住了") && line.contains("重新插拔接收器"), "{line}");
        let line = describe_probe(&Probe::Silent, &YC500, (0x3151, 0x4011), Some(&MODELS[0]));
        assert!(line.contains("认出过 Keydous NJ98") && !line.contains("不是这个方案"), "{line}");
    }

    #[test]
    fn untested_writes_are_refused() {
        let nj98 = &MODELS[0];
        let colors = Setting::KeyColors { slot: 0, colors: vec![] };
        // NJ98 两种连接都验证过全部写入
        for link in [Link::Wired, Link::Dongle] {
            assert!(allowed(nj98, link, &colors).is_ok());
            assert!(allowed(nj98, link, &Setting::ReportRate(1000)).is_ok());
            assert!(allowed(nj98, link, &Setting::Effect(Effect::Off)).is_ok());
            assert!(unverified(nj98, link).is_empty());
        }
        assert!(allowed(nj98, Link::Dongle, &Setting::Dpi(800)).is_err());
        // 有线下只验证了回报率和灯效的型号：单键灯色（含切换自定义灯色）不让改
        let mut partly = *nj98;
        partly.features.wired_tested.key_colors = models::Tested::Read("2026-12-05");
        let Err(ApplyError::Failed(why)) = allowed(&partly, Link::Wired, &colors) else {
            panic!("有线下不该让改单键灯色")
        };
        assert!(why.contains("有线连接下还没实机验证过改单键灯色"), "{why}");
        assert!(allowed(&partly, Link::Wired, &Setting::CustomLight { slot: 0, brightness: 2 }).is_err());
        assert!(allowed(&partly, Link::Wired, &Setting::ReportRate(1000)).is_ok());
        assert!(allowed(&partly, Link::Dongle, &colors).is_ok());
        // 界面据此说明哪些功能暂时不开放
        assert_eq!(unverified(&partly, Link::Wired), ["单键灯色"]);
        // 什么都没验证过的型号：功能都列出来，写入全部拒绝
        let mut fresh = *nj98;
        fresh.features.wired_tested = models::UNTESTED;
        assert_eq!(unverified(&fresh, Link::Wired), ["回报率", "灯效", "单键灯色"]);
        assert!(allowed(&fresh, Link::Wired, &Setting::ReportRate(1000)).is_err());
    }

    #[test]
    fn report_rate_write() {
        // 04 00 01 … 校验在第 7 字节
        let p = rate_payload(F, 1);
        assert_eq!(&p[..9], &[0x00, 0x04, 0x00, 0x01, 0, 0, 0, 0, 0xFF - 0x05]);
    }

    #[test]
    fn light_writes_follow_the_keydous_layout() {
        // 常亮红色：07 01 04 04 07 FF 00 00，校验在第 8 字节
        let p = light_payload(F, &Effect::Static { rgb: [0xFF, 0, 0] });
        let body = [0x07, 0x01, 0x04, 0x04, 0x07, 0xFF, 0x00, 0x00];
        let sum: u32 = body.iter().map(|&x| u32::from(x)).sum();
        assert_eq!(&p[1..9], &body);
        assert_eq!(p[9], 0xFF - (sum & 0xFF) as u8);
        // 关灯
        assert_eq!(&light_payload(F, &Effect::Off)[1..3], &[0x07, 0x00]);
        // 呼吸：4 秒一次 → 速度 2（第 2 字节 = 4 − 2），强度 60 → 亮度 3
        let b = light_payload(F, &Effect::Breathe { rgb: [0, 0x80, 0xFF], period_ms: 4000, intensity: 60 });
        assert_eq!(&b[1..9], &[0x07, 0x02, 0x02, 0x03, 0x07, 0x00, 0x80, 0xFF]);
        // 循环用霓虹模式（3）；纯白换成 FA FF FA
        assert_eq!(light_payload(F, &Effect::Cycle { period_ms: 10000, intensity: 0 })[2], 3);
        assert_eq!(&light_payload(F, &Effect::Static { rgb: [0xFF; 3] })[6..9], &[0xFA, 0xFF, 0xFA]);
    }

    #[test]
    fn picture_check_rereads_a_chunk_that_comes_back_empty() {
        // 2026-12-06 实测：经接收器整张写完 0.5 秒后，第 0 块读回全 0，过一会儿再读就对了
        let expected: Vec<u8> = (0..128u8).map(|i| i | 1).collect();
        let mut first = true;
        let ok = picture_check(&expected, 2, 3, |c| {
            let want = expected[c as usize * 64..c as usize * 64 + 64].to_vec();
            if c == 0 && std::mem::take(&mut first) { Some(vec![0; 64]) } else { Some(want) }
        });
        assert!(ok);
        // 一直不对（写坏了）还是报不对，每块最多读 tries 次
        let mut reads = 0;
        let mut wrong = expected.clone();
        wrong[70] ^= 0xFF;
        assert!(!picture_check(&expected, 2, 3, |c| {
            reads += 1;
            Some(wrong[c as usize * 64..c as usize * 64 + 64].to_vec())
        }));
        assert_eq!(reads, 1 + 3, "第 0 块一次就对，第 1 块读满 3 次");
        // 第 0 字节经接收器偶尔被清成 0，不算不对
        let mut zero0 = expected[..64].to_vec();
        zero0[0] = 0;
        assert!(picture_check(&expected[..64], 1, 1, |_| Some(zero0.clone())));
    }

    #[test]
    fn current_effect_is_read_back_from_the_light_reply() {
        // 写进去的灯效，读回（87 + 同样的参数）能还原成同一个灯效；周期、强度按档位取代表值
        for e in [
            Effect::Off,
            Effect::Static { rgb: [0xFF, 0, 0] },
            Effect::Static { rgb: [0xFF; 3] }, // 纯白写成 FA FF FA，读回还是纯白
            Effect::Breathe { rgb: [0, 0x80, 0xFF], period_ms: 4000, intensity: 100 },
            Effect::Cycle { period_ms: 8000, intensity: 50 },
        ] {
            let w = light_payload(F, &e);
            let mut r = vec![0x87];
            r.extend_from_slice(&w[2..9]);
            assert_eq!(parse_light(F, &reply(&r)), Some(e));
        }
        // 2026-12-02 实测的读回：常亮 E0605F
        assert_eq!(
            parse_light(F, &reply(&[0x87, 0x01, 0x04, 0x04, 0x07, 0xE0, 0x60, 0x5F])),
            Some(Effect::Static { rgb: [0xE0, 0x60, 0x5F] })
        );
        // 自定义灯色（模式 13）不算这几种灯效；回包不是灯效也不算
        assert_eq!(parse_light(F, &reply(&[0x87, 0x0D, 0x04, 0x02, 0x00, 0x00, 0xC8, 0xC8])), None);
        assert_eq!(parse_light(F, &reply(&[0x84, 0x01, 0x04, 0x04, 0x07, 0xE0, 0x60, 0x5F])), None);
    }

    #[test]
    fn readback_check_uses_the_parameter_bytes() {
        // 2026-12-02 实测：写常亮红色后读回 87 01 04 04 07 FF 00 00
        let written = light_payload(F, &Effect::Static { rgb: [0xFF, 0, 0] });
        assert!(light_matches(F, &reply(&[0x87, 0x01, 0x04, 0x04, 0x07, 0xFF, 0x00, 0x00]), &written));
        // 写呼吸蓝色（强度 100 → 亮度 4）后读回 87 02 02 04 07 00 80 FF
        let written = light_payload(F, &Effect::Breathe { rgb: [0, 0x80, 0xFF], period_ms: 4000, intensity: 100 });
        assert!(light_matches(F, &reply(&[0x87, 0x02, 0x02, 0x04, 0x07, 0x00, 0x80, 0xFF]), &written));
        // 颜色不一样、或者回包不是灯效，都不算
        assert!(!light_matches(F, &reply(&[0x87, 0x02, 0x02, 0x04, 0x07, 0x00, 0x80, 0xFE]), &written));
        assert!(!light_matches(F, &reply(&[0x84, 0x02, 0x02, 0x04, 0x07, 0x00, 0x80, 0xFF]), &written));
    }

    #[test]
    fn custom_light_state_and_payloads() {
        // 2026-12-04 实测：自定义灯色第 1 套 87 0D 04 02 00 00 C8 C8；第 3 套选项是 0x20；常亮不是自定义
        let s = key_lighting(F, &nj98_keys(), Some(&reply(&[0x87, 0x0D, 0x04, 0x02, 0x00, 0x00, 0xC8, 0xC8])));
        assert_eq!((s.active, s.slot, s.brightness, s.slots), (true, 0, 2, 5));
        let s = key_lighting(F, &nj98_keys(), Some(&reply(&[0x87, 0x0D, 0x04, 0x02, 0x20, 0x00, 0xC8, 0xC8])));
        assert_eq!((s.active, s.slot), (true, 2));
        assert!(!key_lighting(F, &nj98_keys(), Some(&reply(&[0x87, 0x01, 0x04, 0x04, 0x07, 0xE0, 0x60, 0x5F]))).active);
        assert!(!key_lighting(F, &nj98_keys(), None).active);
        assert_eq!(picture_slot(F, &reply(&[0x87, 0x0D, 0x04, 0x02, 0x10])), Some(1));
        // 切到第 2 套、亮度 2：07 0D 04 02 10 00 C8 C8，校验在第 8 字节
        assert_eq!(&picture_light_payload(F, 1, 2)[1..9], &[0x07, 0x0D, 0x04, 0x02, 0x10, 0x00, 0xC8, 0xC8]);
        // 第 1 套 Esc 改成 EE129A：14 00 00 00 00 00 00 EB EE 12 9A（实测写入后读回一致）
        assert_eq!(&key_color_payload(F, 0, 0, [0xEE, 0x12, 0x9A])[1..12], &[0x14, 0, 0, 0, 0, 0, 0, 0xEB, 0xEE, 0x12, 0x9A]);
    }

    #[test]
    fn picture_write_payloads() {
        // 7 块：[0C 00 80 01 块号 00 00 校验] + 56 字节数据（2026-12-04 经接收器实测整张写入后读回一致）
        let pic: Vec<u8> = (0..384).map(|i| i as u8).collect();
        let p = picture_payloads(F, &pic);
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
        let m = nj98_matrix();
        // 普通键按 HID 键码，特殊键按界面键位数据里的 4 字节编码
        assert_eq!(matrix_index(m, 41), Some(0)); // Esc
        assert_eq!(matrix_index(m, 226), Some(23)); // 左 Alt，不是旋钮按下（03 00 E2 00）
        assert_eq!(matrix_index(m, 167_837_696), Some(65)); // Fn 0A 01 00 00
        assert_eq!(matrix_index(m, 50_369_025), Some(90)); // 计算器 03 00 92 01
        assert_eq!(matrix_index(m, 0), None);
        assert_eq!(matrix_index(m, 0x1234_5678), None);
        // 颜色图 → 键码：空位不返回，键码换回界面用的写法
        let mut pic = vec![0u8; 384];
        pic[0..3].copy_from_slice(&[0xEE, 0x12, 0x9A]);
        pic[65 * 3..65 * 3 + 3].copy_from_slice(&[1, 2, 3]);
        let colors = picture_colors(m, &pic);
        assert_eq!(colors.len(), m.iter().filter(|c| **c != 0).count());
        assert_eq!(colors[0], KeyColor { code: 41, rgb: [0xEE, 0x12, 0x9A] });
        assert!(colors.contains(&KeyColor { code: 167_837_696, rgb: [1, 2, 3] }));
    }

    /// 界面键位数据（app/ui/js/keyboards/layouts.js 里的 JSON）里某把键盘的全部键码：模板的键（符号键码按 codes 给值，
    /// 没给值的跳过）去掉 remove、加上 add 和旋钮。规则和界面的 buildLayout 一样。
    fn layout_codes(name: &str) -> Option<Vec<u32>> {
        let js = include_str!("../../../../../app/ui/js/keyboards/layouts.js");
        let json = &js[js.find("LAYOUT_DATA = ").unwrap() + 14..js.rfind(';').unwrap()];
        let data: serde_json::Value = serde_json::from_str(json).expect("layouts.js 里的 LAYOUT_DATA 不是严格 JSON");
        let kb = data["keyboards"].get(name)?;
        let base = &data["templates"][kb["base"].as_str()?];
        let removed: Vec<u64> = kb["remove"].as_array().map_or(vec![], |a| a.iter().filter_map(|v| v.as_u64()).collect());
        let mut codes = Vec::new();
        for row in base["rows"].as_array()? {
            for item in row["keys"].as_array()? {
                let Some(k) = item.as_array() else { continue };
                let code = match &k[1] {
                    serde_json::Value::String(sym) => kb["codes"][sym.as_str()].as_u64(),
                    v => v.as_u64(),
                };
                if let Some(c) = code.filter(|c| !removed.contains(c)) {
                    codes.push(c as u32);
                }
            }
        }
        for k in kb["add"].as_array().into_iter().flatten() {
            codes.push(k[1].as_u64()? as u32);
        }
        for c in kb["knob"]["codes"].as_array().into_iter().flatten() {
            codes.push(c.as_u64()? as u32);
        }
        Some(codes)
    }

    #[test]
    fn layout_keys_all_have_a_matrix_position() {
        // 每个有单键灯光的型号：界面有它的键位数据时，每个键（含旋钮）都要能找到矩阵位置、不能重复，否则那个键改不了色
        for m in MODELS {
            let Some(k) = m.features.key_colors else { continue };
            let Some(codes) = layout_codes(k.layout) else { continue }; // 没有键位数据的按矩阵画方格
            assert!(codes.len() >= 98 || m.id != 1021, "NJ98 只有 {} 个键", codes.len());
            for c in &codes {
                assert!(matrix_index(k.matrix, *c).is_some(), "{} 的键码 {c} 找不到矩阵位置", m.name);
                assert_eq!(codes.iter().filter(|o| *o == c).count(), 1, "{} 的键码 {c} 重复", m.name);
            }
        }
        // NJ98 的键位数据：98 个键 + 旋钮三段
        assert_eq!(layout_codes("nj98").map(|c| c.len()), Some(101));
    }

    #[test]
    fn matrix_is_sent_for_the_grid_fallback() {
        // 界面没有键位数据时按矩阵画方格：键码换成界面写法，空位是 0，NJ98 每列 6 个位置
        let s = key_lighting(F, &nj98_keys(), None);
        assert_eq!((s.matrix.len(), s.grid_rows), (128, 6));
        assert_eq!((s.matrix[0], s.matrix[6], s.matrix[65], s.matrix[90]), (41, 0, 167_837_696, 50_369_025));
    }

    #[test]
    fn speed_and_brightness_levels() {
        let speeds = [10000, 6000, 4000, 2500, 1000].map(|p| speed_of(F, p));
        assert_eq!(speeds, [0, 1, 2, 3, 4]);
        let levels = [0, 1, 25, 26, 100].map(|i| brightness_of(F, i));
        assert_eq!(levels, [4, 1, 1, 2, 4]);
    }
}
