//! 罗技 HID++ 驱动：接收器（Unifying / Bolt / LIGHTSPEED / Nano / 直通）、USB 线、蓝牙和 G 系列耳机。
//! 协议细节在 hidpp crate 里，这里负责找设备、缓存身份、处理睡眠和改设置。

use std::collections::{HashMap, HashSet};

use hidpp::device::{Device, DeviceKind, Error as HidppError, LedZone, PING_TIMEOUT_ASLEEP, PING_TIMEOUT_FIRST, Presence};
use hidpp::transport::{Endpoint, EndpointKind, LOGITECH_VID, PairedSlot, discover_in};

use super::{ApplyError, Ctx, Driver};
use crate::model::{DeviceInfo, Dpi, Kind, Rate, Setting, now, short_hash};

/// (物理接口, 槽位)
type SlotId = (String, u8);

/// 一个槽位上缓存的东西：设备身份、功能索引表、灯区，以及上一次的读数。
#[derive(Default)]
struct Slot {
    unit: Option<u32>,
    name: String,
    kind: Option<Kind>,
    features: HashMap<u16, u8>,
    zones: Option<Vec<LedZone>>,
    /// 设备说能不能读当前灯效（0x8070 getInfo 的扩展能力）；还没问过是 None
    led_readable: Option<bool>,
    /// 上一轮没回应：这一轮只短试一下（myfinder 的做法），免得每轮白等 2 秒。
    asleep: bool,
    last: Option<DeviceInfo>,
}

#[derive(Default)]
pub struct Logitech {
    endpoints: Vec<Endpoint>,
    slots: HashMap<SlotId, Slot>,
    /// 上一轮返回的设备 key → 槽位，改设置时用。
    keys: HashMap<String, SlotId>,
    /// 读不出配对寄存器的接收器：以后直接逐个 ping，不再每轮白等寄存器超时。
    /// 重新枚举（插拔、手动刷新、10 分钟到期）时清空，偶发失败不会被永久记住。
    no_pairing: HashSet<String>,
    /// 这一轮遇到的读写错误（权限不足、句柄坏了等），给界面显示。每轮重新收集。
    problems: Vec<String>,
    /// 上一轮有接口读写出错：下一轮重新打开全部接口（最常见的原因是拔插过）。
    stale: bool,
}

impl Driver for Logitech {
    fn id(&self) -> &'static str {
        "logitech"
    }

    fn poll(&mut self, ctx: &Ctx) -> Vec<DeviceInfo> {
        if ctx.rescanned {
            self.no_pairing.clear();
        }
        if ctx.rescanned || self.stale || self.endpoints.is_empty() {
            self.stale = false;
            match discover_in(ctx.api) {
                Ok(eps) => self.endpoints = eps,
                Err(e) => eprintln!("罗技：枚举失败：{e}"),
            }
            // 已经不存在的接口，丢掉它的缓存
            let alive: Vec<&String> = self.endpoints.iter().map(|e| &e.instance).collect();
            self.slots.retain(|(inst, _), _| alive.contains(&inst));
            self.no_pairing.retain(|inst| alive.contains(&inst));
        }
        self.keys.clear();
        self.problems.clear();
        let mut out = Vec::new();
        for ep in &self.endpoints {
            // 接收器优先读配对寄存器，只问真正配对了的槽位
            let paired = if self.no_pairing.contains(&ep.instance) { None } else { ep.paired_slots() };
            if paired.is_none() && ep.is_receiver() {
                self.no_pairing.insert(ep.instance.clone());
            }
            let slots: Vec<(u8, Option<PairedSlot>)> = match paired {
                Some(paired) => paired.into_iter().map(|p| (p.index, Some(p))).collect(),
                None => ep.candidate_slots().into_iter().map(|i| (i, None)).collect(),
            };
            for (idx, pairing) in slots {
                if let Some(info) = read_slot(&mut self.slots, ep, idx, pairing, &mut self.problems, &mut self.stale) {
                    record_device(&mut out, &mut self.keys, info, (ep.instance.clone(), idx));
                }
            }
        }
        out
    }

    fn apply(&mut self, _ctx: &Ctx, key: &str, setting: &Setting) -> Result<(), ApplyError> {
        if matches!(setting, Setting::CustomLight { .. } | Setting::KeyColors { .. }) {
            return Err(ApplyError::Failed("这个设备没有单键灯光".into()));
        }
        let Some(id) = self.keys.get(key).cloned() else { return Err(ApplyError::Failed("设备已断开".into())) };
        let Some(ep) = self.endpoints.iter().find(|e| e.instance == id.0) else {
            return Err(ApplyError::Stale("接收器已拔出".into()));
        };
        let slot = self.slots.entry(id.clone()).or_default();
        let mut d = Device::with_features(&ep.transport, id.1, std::mem::take(&mut slot.features));
        let result = match setting {
            Setting::Dpi(v) => d.set_dpi(*v),
            Setting::ReportRate(hz) => d.set_report_rate(*hz),
            Setting::Effect(effect) => {
                if slot.zones.is_none() {
                    slot.zones = d.led_zones().ok();
                }
                match slot.zones.as_deref() {
                    Some(zones) if !zones.is_empty() => d.set_effect_all(zones, effect),
                    _ => Err(HidppError::Unsupported(hidpp::led::FEATURE_COLOR_LED_EFFECTS)),
                }
            }
            // 前面已经拦下
            Setting::CustomLight { .. } | Setting::KeyColors { .. } => Ok(()),
        };
        slot.features = d.into_features();
        result.map_err(|e| match e {
            HidppError::Io(m) => ApplyError::Stale(m),
            other => ApplyError::Failed(other.to_string()),
        })
    }

    fn problems(&self) -> Vec<String> {
        self.problems.clone()
    }
}

/// 读一个槽位。没有设备时返回 None；设备在睡觉时返回上一次的读数（标成离线）。
/// 读写出错（不是超时）时记进 `problems`、标记下一轮重开接口，同样先显示上次的读数。
fn read_slot(
    slots: &mut HashMap<SlotId, Slot>,
    ep: &Endpoint,
    idx: u8,
    pairing: Option<PairedSlot>,
    problems: &mut Vec<String>,
    stale: &mut bool,
) -> Option<DeviceInfo> {
    let id: SlotId = (ep.instance.clone(), idx);
    let slot = slots.entry(id.clone()).or_default();
    let timeout = if slot.asleep { PING_TIMEOUT_ASLEEP } else { PING_TIMEOUT_FIRST };
    match ep.probe(idx, timeout) {
        Ok(Presence::Online(..)) => slot.asleep = false,
        Ok(Presence::Empty) => {
            // 槽位空了：忘掉之前的设备，以后配对的新设备从头读
            slots.remove(&id);
            return None;
        }
        // 读写出错（权限不足、句柄坏了）：和睡眠分开，让界面能看到原因
        Err(HidppError::Io(m)) => {
            problems.push(format!("罗技 {}（槽位 {idx}）：读写出错，{m}。下一轮会重新连接", ep.transport.product));
            *stale = true;
            return slot.last.as_ref().map(|l| DeviceInfo { online: false, ..l.clone() });
        }
        // 没回应、关机、老协议、其他错误码、超时：按睡眠处理，保留上一次的读数，显示成离线
        _ => {
            slot.asleep = true;
            return slot.last.as_ref().map(|l| DeviceInfo { online: false, ..l.clone() });
        }
    }

    let mut d = Device::with_features(&ep.transport, idx, std::mem::take(&mut slot.features));
    let unit = d.unit_id().ok().flatten().or(pairing.and_then(|p| p.serial));
    if slot.unit.is_some() && unit.is_some() && unit != slot.unit {
        // 槽位换了一台设备：缓存全部作废
        *slot = Slot::default();
        d = Device::new(&ep.transport, idx);
    }
    slot.unit = unit;
    if slot.name.is_empty() {
        slot.name = d.name().unwrap_or_default();
    }
    if slot.kind.is_none() {
        slot.kind = d.kind().ok().map(|k| match k {
            DeviceKind::Mouse => Kind::Mouse,
            DeviceKind::Keyboard => Kind::Keyboard,
            DeviceKind::Headset => Kind::Headset,
            DeviceKind::Other if ep.kind == EndpointKind::Headset => Kind::Headset,
            DeviceKind::Other => Kind::Other,
        });
    }
    let kind = slot.kind.unwrap_or(if ep.kind == EndpointKind::Headset { Kind::Headset } else { Kind::Other });
    let name = if slot.name.is_empty() { ep.transport.product.clone() } else { slot.name.clone() };

    let battery = d.battery().ok();
    let dpi = if kind == Kind::Mouse {
        d.dpi().ok().map(|(choices, current, default)| Dpi { current, default, choices })
    } else {
        None
    };
    let rate = d.report_rate().ok().map(|(choices, current)| Rate { current, choices, writable: d.report_rate_writable() });
    if slot.zones.is_none() {
        slot.zones = match d.led_zones() {
            Ok(z) => Some(z),
            Err(HidppError::Unsupported(_)) => Some(Vec::new()),
            Err(_) => None, // 临时读不到，下一轮再试
        };
    }
    // 能读当前灯效的设备每轮读一次；各灯区不一样时（界面只有一个灯效）不报
    let zones = slot.zones.clone().unwrap_or_default();
    if slot.led_readable.is_none() && !zones.is_empty() {
        slot.led_readable = d.led_info().ok().map(|i| i.readable);
    }
    let effect = if slot.led_readable == Some(true) { same_effect(&mut d, &zones) } else { None };
    slot.features = d.into_features();

    let key = match unit {
        // unit id 跟着设备走：换接收器、换线连都不变
        Some(u) => format!("logitech:{u:08X}"),
        None => format!("logitech:{:04x}:{}:{idx:02x}", ep.transport.product_id, short_hash(&ep.instance)),
    };
    let info = DeviceInfo {
        key,
        driver: "logitech",
        model: model_of(&name),
        kind,
        brand: "Logitech".into(),
        name,
        conn: conn_of(ep),
        online: true,
        seen_at: now(),
        source: "HID++".into(),
        vid: Some(LOGITECH_VID),
        pid: Some(ep.transport.product_id),
        wpid: pairing.map(|p| p.wpid),
        battery,
        dpi,
        rate,
        zones,
        effect,
        eta: None,
        notice: None,
        key_lighting: None,
        unverified: Vec::new(),
    };
    slot.last = Some(info.clone());
    Some(info)
}

/// 每个灯区当前的灯效都一样时返回它；有一个区读不出来或不一样就是 None。
fn same_effect<T: hidpp::device::Transport>(d: &mut Device<T>, zones: &[LedZone]) -> Option<hidpp::led::Effect> {
    let mut all = zones.iter().map(|z| d.zone_effect(z).ok().flatten());
    let first = all.next()??;
    all.all(|e| e.as_ref() == Some(&first)).then_some(first)
}

/// 由设备名推出型号 id：小写、去掉品牌前缀、非字母数字换成连字符。
pub fn model_of(name: &str) -> String {
    let n = name.to_lowercase();
    if n.contains("pro") && n.contains("wireless") && !n.contains("superlight") {
        return "logitech:pro-wireless".into();
    }
    if n.contains("m650") {
        return "logitech:m650".into();
    }
    let slug: String = n
        .trim_start_matches("logitech")
        .trim_start_matches("logi")
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    format!("logitech:{}", slug.split('-').filter(|s| !s.is_empty()).collect::<Vec<_>>().join("-"))
}

fn conn_of(ep: &Endpoint) -> String {
    match ep.kind {
        EndpointKind::Passthrough => "LIGHTSPEED 接收器".into(),
        EndpointKind::Receiver => match ep.transport.product_id {
            0xC539 | 0xC53A | 0xC53D | 0xC53F | 0xC541 | 0xC545 | 0xC547 | 0xC54D => "LIGHTSPEED 接收器".into(),
            0xC548 => "Bolt 接收器".into(),
            0xC52B | 0xC532 => "Unifying 接收器".into(),
            _ => "接收器".into(),
        },
        EndpointKind::Headset => "无线接收器".into(),
        EndpointKind::Bluetooth => "蓝牙".into(),
        EndpointKind::Wired => "USB".into(),
    }
}

// 接收器可能仍保留同一设备的离线读数。展示和写入必须选中同一条连接。
fn record_device(out: &mut Vec<DeviceInfo>, routes: &mut HashMap<String, SlotId>, info: DeviceInfo, route: SlotId) {
    if let Some(old) = out.iter_mut().find(|d| d.key == info.key) {
        if old.online || (!info.online && old.seen_at >= info.seen_at) {
            return;
        }
        routes.insert(info.key.clone(), route);
        *old = info;
    } else {
        routes.insert(info.key.clone(), route);
        out.push(info);
    }
}

#[test]
fn online_route_wins_in_both_enumeration_orders() {
    for first in [true, false] {
        let mut out = Vec::new();
        let mut routes = HashMap::new();
        for online in [first, !first] {
            let mut info = DeviceInfo::basic("logitech", "unit".into(), "G".into(), Kind::Mouse);
            info.online = online;
            let route = if online { "usb" } else { "receiver" };
            record_device(&mut out, &mut routes, info, (route.into(), 1));
        }
        assert_eq!(out.len(), 1);
        assert!(out[0].online);
        assert_eq!(routes[&out[0].key].0, "usb");
    }
}
