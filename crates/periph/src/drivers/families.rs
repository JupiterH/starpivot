//! 数据驱动的设备支持（「方案族」）：不写代码，用一份 JSON 描述一类设备怎么读电量。
//!
//! 思路和数据格式来自 myfinder-device-battery 的 architecture-v2（engine/families/），
//! 这里是独立的 Rust 实现，接受同一种 schema 1 文件，内置数据见 `crates/periph/devices/`。
//!
//! 一份文件说明：哪些 VID/PID（可再按产品名、接口号、用途页筛选）、报告 ID 和长度、
//! 发什么请求（或只听）、回包里哪些字节必须是什么值、电量和充电状态在哪个字节。
//!
//! 安全约束（解析时检查，不满足整份文件被拒绝）：
//! * 只有四种读法：output（写输出报告再读输入报告）、feature（发特性报告再取回）、
//!   featureGet（只取特性报告）、listen（只听不发）；
//! * 只碰厂商自定义用途页（0xFF00 以上），不会向键盘、鼠标的标准集合发东西；
//! * 请求首字节必须是声明的报告 ID，长度不能超过声明的报告长度；
//! * 回包必须先通过全部匹配规则（帧头、长度、取值范围、校验和）才算读数，
//!   原样回显的请求不算；电量必须落在声明的范围里。
//!
//! 这些数据只描述只读的电量读法，不能写设备（DPI、灯光要写专用驱动）。

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use hidapi::{BusType, DeviceInfo as HidInfo, HidDevice};
use hidpp::battery::{Battery, ChargeState};
use serde::Deserialize;
use serde::de::{self, Deserializer};

use super::{Ctx, Driver};
use crate::model::{DeviceInfo, Kind, now, short_hash};

/// 内置的方案族数据（来自 myfinder-device-battery，见 devices/README.md）。
const BUILTIN: &[(&str, &str)] = &[
    ("dareu_jm_24g.json", include_str!("../../devices/dareu_jm_24g.json")),
    ("eweadn_beiyin.json", include_str!("../../devices/eweadn_beiyin.json")),
    ("eweadn_wired_identify.json", include_str!("../../devices/eweadn_wired_identify.json")),
    ("fifine_ht6.json", include_str!("../../devices/fifine_ht6.json")),
    ("incott_8k_passive.json", include_str!("../../devices/incott_8k_passive.json")),
    ("lofree_flow.json", include_str!("../../devices/lofree_flow.json")),
    ("machenike_l7_air.json", include_str!("../../devices/machenike_l7_air.json")),
    ("razer_blackshark_v3_pro_rx.json", include_str!("../../devices/razer_blackshark_v3_pro_rx.json")),
    ("razer_blackshark_v3_pro_xbox_rx.json", include_str!("../../devices/razer_blackshark_v3_pro_xbox_rx.json")),
    ("rongyuan.json", include_str!("../../devices/rongyuan.json")),
    ("rongyuan_checksum.json", include_str!("../../devices/rongyuan_checksum.json")),
    ("rongyuan_mouse.json", include_str!("../../devices/rongyuan_mouse.json")),
    ("urx_core75.json", include_str!("../../devices/urx_core75.json")),
];

const MAX_REPORT: usize = 256;
const MAX_TIMEOUT_MS: u64 = 3000;
const MAX_READS: u32 = 64;

// ---------- 数据格式 ----------

fn hex_byte<'de, D: Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    let s = String::deserialize(d)?;
    u8::from_str_radix(s.trim(), 16).map_err(|_| de::Error::custom(format!("不是一个十六进制字节：{s}")))
}

fn hex_byte_opt<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u8>, D::Error> {
    hex_byte(d).map(Some)
}

fn hex_u16<'de, D: Deserializer<'de>>(d: D) -> Result<u16, D::Error> {
    let s = String::deserialize(d)?;
    u16::from_str_radix(s.trim(), 16).map_err(|_| de::Error::custom(format!("不是一个四位十六进制数：{s}")))
}

fn hex_bytes<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
    let s = String::deserialize(d)?;
    s.split_whitespace()
        .map(|b| u8::from_str_radix(b, 16).map_err(|_| de::Error::custom(format!("请求里有不是十六进制的字节：{b}"))))
        .collect()
}

fn hex_bytes_opt<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<u8>>, D::Error> {
    hex_bytes(d).map(Some)
}

/// 规则列表可以写成一个对象或一个数组（和 myfinder spec.py 的 _rules 一致）。
fn rules<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Rule>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        One(Rule),
        Many(Vec<Rule>),
    }
    Ok(match OneOrMany::deserialize(d)? {
        OneOrMany::One(r) => vec![r],
        OneOrMany::Many(v) => v,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FamilyFile {
    schema: u32,
    id: String,
    name: String,
    kind: String,
    #[serde(default)]
    verification_level: Option<String>,
    devices: Vec<DeviceEntry>,
    #[serde(default)]
    interface: Option<i32>,
    collections: Vec<Collection>,
    reports: Reports,
    reads: Vec<Read>,
    /// 这一族的 VID/PID 被多个品牌共用（同一家方案商的接收器），`devices` 里的 `name`
    /// 只是上游实测过的某一款，不能当成眼前这台设备的型号。兼容 myfinder 的 `preferProductName`。
    #[serde(default, alias = "preferProductName")]
    shared_ids: bool,
    // 其余字段（source、standAsideFor 等）只是说明，不影响读取
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DeviceEntry {
    #[serde(deserialize_with = "hex_u16")]
    vendor_id: u16,
    #[serde(deserialize_with = "hex_u16")]
    product_id: u16,
    name: String,
    #[serde(default)]
    product_string: Option<String>,
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Collection {
    #[serde(deserialize_with = "hex_u16")]
    usage_page: u16,
    #[serde(deserialize_with = "hex_u16")]
    usage: u16,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Reports {
    #[serde(default)]
    input: Option<Report>,
    #[serde(default)]
    output: Option<Report>,
    #[serde(default)]
    feature: Option<Report>,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(deny_unknown_fields)]
struct Report {
    #[serde(deserialize_with = "hex_byte")]
    id: u8,
    length: usize,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(deny_unknown_fields)]
struct Rule {
    at: usize,
    #[serde(deserialize_with = "hex_byte")]
    eq: u8,
    #[serde(default, deserialize_with = "hex_byte_opt")]
    mask: Option<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Checksum {
    #[serde(default)]
    sum: Option<[usize; 2]>,
    #[serde(default)]
    xor: Option<[usize; 2]>,
    #[serde(deserialize_with = "hex_byte")]
    equals: u8,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Span {
    at: usize,
    count: usize,
    #[serde(deserialize_with = "hex_byte")]
    min: u8,
    #[serde(deserialize_with = "hex_byte")]
    max: u8,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(deny_unknown_fields)]
struct Percent {
    at: usize,
    min: u8,
    max: u8,
    #[serde(default, deserialize_with = "hex_byte_opt")]
    mask: Option<u8>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Variant {
    #[serde(default, deserialize_with = "rules")]
    when: Vec<Rule>,
    percent: Percent,
    #[serde(default)]
    charging: Option<Rule>,
    #[serde(default)]
    charging_always: bool,
    #[serde(default, deserialize_with = "rules")]
    asleep: Vec<Rule>,
    #[serde(default, deserialize_with = "rules")]
    require: Vec<Rule>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Reply {
    #[serde(default)]
    length: Option<usize>,
    #[serde(rename = "match", deserialize_with = "rules")]
    match_: Vec<Rule>,
    #[serde(default)]
    spans: Vec<Span>,
    #[serde(default)]
    checksum: Option<Checksum>,
    #[serde(default, deserialize_with = "rules")]
    asleep: Vec<Rule>,
    #[serde(default)]
    percent: Option<Percent>,
    #[serde(default)]
    charging: Option<Rule>,
    #[serde(default)]
    charging_always: bool,
    #[serde(default)]
    variants: Vec<Variant>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Gate {
    #[serde(deserialize_with = "hex_bytes")]
    request: Vec<u8>,
    #[serde(rename = "match", deserialize_with = "rules")]
    match_: Vec<Rule>,
    #[serde(default)]
    checksum: Option<Checksum>,
    online: Rule,
    #[serde(default)]
    offline: Option<Rule>,
    #[serde(default)]
    length: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Read {
    name: String,
    transport: String,
    #[serde(default, deserialize_with = "hex_bytes_opt")]
    request: Option<Vec<u8>>,
    #[serde(default)]
    timeout_ms: Option<u64>,
    #[serde(default)]
    max_reads: Option<u32>,
    reply: Reply,
    #[serde(default)]
    gate: Option<Gate>,
}

/// 一份校验通过的方案族。
pub struct Family {
    file: FamilyFile,
    /// 这份数据的来源说明，例如「内置」或用户文件名。
    origin: String,
}

impl Family {
    /// 解析并检查一份 JSON。
    pub fn parse(text: &str, origin: &str) -> Result<Family, String> {
        let file: FamilyFile = serde_json::from_str(text).map_err(|e| format!("格式错误：{e}"))?;
        validate(&file)?;
        Ok(Family { file, origin: origin.into() })
    }

    pub fn id(&self) -> &str {
        &self.file.id
    }

    /// 这份数据列出的设备数量。
    pub fn device_count(&self) -> usize {
        self.file.devices.len()
    }

    /// 这个 HID 集合是不是这个方案族的设备，是的话返回型号名。
    fn matches(&self, info: &HidInfo) -> Option<&DeviceEntry> {
        let f = &self.file;
        if !f.collections.iter().any(|c| c.usage_page == info.usage_page() && c.usage == info.usage()) {
            return None;
        }
        if f.interface.is_some_and(|i| i != info.interface_number()) {
            return None;
        }
        f.devices.iter().find(|d| {
            d.vendor_id == info.vendor_id()
                && d.product_id == info.product_id()
                && d.product_string.as_deref().is_none_or(|p| info.product_string() == Some(p))
        })
    }
}

/// 设备的显示名、品牌，以及要补进来源说明的一句话。
///
/// ID 多家共用时不猜型号和品牌：名字只写连接方式和类型（「2.4G 键盘」「蓝牙鼠标」
/// 「有线鼠标」），品牌留空，数据里登记的型号名放进来源说明供参考。
/// 例如 3151:4011 既是 AJAZZ AK870 也是 Keydous NJ98 的接收器，接收器报的产品名也只是
/// 通用的「2.4G Wireless Keyboard」。用户可以在界面里给设备改名。
fn naming(file: &FamilyFile, entry: &DeviceEntry, bluetooth: bool) -> (String, String, Option<String>) {
    if !file.shared_ids {
        let brand = entry.name.split_whitespace().next().unwrap_or("").to_string();
        return (entry.name.clone(), brand, None);
    }
    let kind = Kind::parse(&file.kind).label();
    let name = if bluetooth {
        format!("蓝牙{kind}")
    } else if file.name.contains("有线") || entry.name.contains("有线") {
        format!("有线{kind}")
    } else {
        format!("2.4G {kind}")
    };
    let note = format!("这个 ID 多家共用，数据里登记为「{}」", entry.name);
    (name, String::new(), Some(note))
}

fn check(ok: bool, msg: impl Into<String>) -> Result<(), String> {
    if ok { Ok(()) } else { Err(msg.into()) }
}

fn validate_rules(rules: &[Rule], max: usize, what: &str) -> Result<(), String> {
    check(rules.len() <= max, format!("{what} 规则太多"))?;
    check(rules.iter().all(|r| r.at < MAX_REPORT), format!("{what} 的位置超出报告长度"))
}

fn validate_percent(p: &Percent) -> Result<(), String> {
    check(p.at < MAX_REPORT && p.min <= p.max && p.max <= 100, "percent 的范围不对（应满足 min ≤ max ≤ 100）")
}

fn validate(f: &FamilyFile) -> Result<(), String> {
    check(f.schema == 1, "只支持 schema 1")?;
    check(
        !f.id.is_empty() && f.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'),
        "id 只能用字母、数字、_ 和 -",
    )?;
    check(!f.name.is_empty(), "缺少 name")?;
    check(!f.devices.is_empty(), "devices 不能为空")?;
    check(!f.collections.is_empty(), "collections 不能为空")?;
    // 只碰厂商自定义集合，不向键盘、鼠标的标准集合发东西
    check(f.collections.iter().all(|c| c.usage_page >= 0xFF00), "只允许厂商自定义用途页（FF00 以上）")?;
    for r in [f.reports.input, f.reports.output, f.reports.feature].into_iter().flatten() {
        check((2..=MAX_REPORT).contains(&r.length), "报告长度不对")?;
    }
    check(!f.reads.is_empty(), "reads 不能为空")?;
    for read in &f.reads {
        let w = format!("读法「{}」", read.name);
        check(read.timeout_ms.unwrap_or(1000) <= MAX_TIMEOUT_MS, format!("{w}：timeoutMs 太大"))?;
        check(read.max_reads.unwrap_or(32) <= MAX_READS, format!("{w}：maxReads 太大"))?;
        let request = read.request.as_deref().unwrap_or(&[]);
        let target = match read.transport.as_str() {
            "listen" => {
                check(f.reports.input.is_some(), format!("{w}：listen 需要声明 input 报告"))?;
                check(request.is_empty() && read.gate.is_none(), format!("{w}：listen 不能发请求"))?;
                None
            }
            "output" => {
                check(f.reports.input.is_some() && f.reports.output.is_some(), format!("{w}：output 需要 input 和 output 报告"))?;
                f.reports.output
            }
            "feature" | "featureGet" => {
                check(f.reports.feature.is_some(), format!("{w}：需要声明 feature 报告"))?;
                f.reports.feature
            }
            other => return Err(format!("{w}：不认识的读法 {other}")),
        };
        if let Some(rep) = target {
            for req in std::iter::once(request).chain(read.gate.as_ref().map(|g| g.request.as_slice())) {
                check(!req.is_empty(), format!("{w}：缺少 request"))?;
                check(req[0] == rep.id, format!("{w}：请求首字节必须是报告 ID {:02X}", rep.id))?;
                check(req.len() <= rep.length, format!("{w}：请求比报告长"))?;
            }
        }
        let r = &read.reply;
        validate_rules(&r.match_, 16, &w)?;
        check(!r.match_.is_empty(), format!("{w}：reply.match 至少要一条"))?;
        validate_rules(&r.asleep, 4, &w)?;
        if r.variants.is_empty() {
            let p = r.percent.as_ref().ok_or(format!("{w}：需要 percent 或 variants"))?;
            validate_percent(p)?;
        } else {
            check(
                r.percent.is_none() && r.charging.is_none() && !r.charging_always,
                format!("{w}：用了 variants 时 percent 要写在 variants 里"),
            )?;
            check(r.variants.len() <= 8, format!("{w}：variants 太多"))?;
            for v in &r.variants {
                validate_percent(&v.percent)?;
                validate_rules(&v.when, 8, &w)?;
                validate_rules(&v.asleep, 4, &w)?;
                validate_rules(&v.require, 8, &w)?;
            }
        }
        if let Some(c) = &r.checksum {
            validate_checksum(c, &w)?;
        }
        if let Some(g) = &read.gate {
            check(read.transport == "output" || read.transport == "feature", format!("{w}：gate 只能用于 output 或 feature"))?;
            validate_rules(&g.match_, 16, &w)?;
            if let Some(c) = &g.checksum {
                validate_checksum(c, &w)?;
            }
        }
    }
    Ok(())
}

fn validate_checksum(c: &Checksum, w: &str) -> Result<(), String> {
    let range = c.sum.or(c.xor).ok_or(format!("{w}：checksum 要写 sum 或 xor"))?;
    check(c.sum.is_some() != c.xor.is_some(), format!("{w}：checksum 只能写 sum 或 xor 其中一个"))?;
    check(range[0] < range[1] && range[1] <= MAX_REPORT, format!("{w}：checksum 范围不对"))
}

// ---------- 执行 ----------

/// 一次读法的结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// 读到了：电量、是否充电（None 表示不知道）。
    Reading(u8, Option<bool>),
    /// 设备说自己在睡觉或离线。
    Asleep,
    /// 没有符合格式的回应。
    Silent,
    /// 读写出错。
    Anomaly,
}

fn holds(data: &[u8], r: &Rule) -> bool {
    data.get(r.at).is_some_and(|b| b & r.mask.unwrap_or(0xFF) == r.eq)
}

fn checksum_ok(data: &[u8], c: &Checksum) -> bool {
    let (range, xor) = match (c.sum, c.xor) {
        (Some(r), _) => (r, false),
        (_, Some(r)) => (r, true),
        _ => return false,
    };
    let Some(span) = data.get(range[0]..range[1]) else { return false };
    let v = if xor { span.iter().fold(0u8, |a, b| a ^ b) } else { span.iter().fold(0u8, |a, b| a.wrapping_add(*b)) };
    v == c.equals
}

/// 帧头、长度、取值范围、校验和都对得上。
fn envelope_ok(data: &[u8], match_: &[Rule], spans: &[Span], checksum: Option<&Checksum>, length: Option<usize>) -> bool {
    length.is_none_or(|l| data.len() == l)
        && match_.iter().all(|r| holds(data, r))
        && spans.iter().all(|s| data.get(s.at..s.at + s.count).is_some_and(|b| b.iter().all(|&x| s.min <= x && x <= s.max)))
        && checksum.is_none_or(|c| checksum_ok(data, c))
}

/// 一种回包布局：没写 variants 时就是 reply 本身那一种。
struct Layout<'a> {
    when: &'a [Rule],
    percent: &'a Percent,
    charging: Option<&'a Rule>,
    always: bool,
    asleep: &'a [Rule],
    require: &'a [Rule],
}

fn parse_reply(reply: &Reply, data: &[u8]) -> Option<Outcome> {
    if !envelope_ok(data, &reply.match_, &reply.spans, reply.checksum.as_ref(), reply.length) {
        return None;
    }
    if reply.asleep.iter().any(|r| holds(data, r)) {
        return Some(Outcome::Asleep);
    }
    let single;
    let layouts: Vec<Layout> = if reply.variants.is_empty() {
        single = reply.percent?;
        vec![Layout {
            when: &[],
            percent: &single,
            charging: reply.charging.as_ref(),
            always: reply.charging_always,
            asleep: &[],
            require: &[],
        }]
    } else {
        reply
            .variants
            .iter()
            .map(|v| Layout {
                when: &v.when,
                percent: &v.percent,
                charging: v.charging.as_ref(),
                always: v.charging_always,
                asleep: &v.asleep,
                require: &v.require,
            })
            .collect()
    };
    for Layout { when, percent, charging, always, asleep, require } in layouts {
        if data.len() <= percent.at || !when.iter().all(|r| holds(data, r)) {
            continue;
        }
        if asleep.iter().any(|r| holds(data, r)) {
            return Some(Outcome::Asleep);
        }
        if !require.iter().all(|r| holds(data, r)) {
            return None;
        }
        let level = data[percent.at] & percent.mask.unwrap_or(0xFF);
        if !(percent.min..=percent.max).contains(&level) {
            return None;
        }
        let chg = if always { Some(true) } else { charging.map(|r| holds(data, r)) };
        return Some(Outcome::Reading(level, chg));
    }
    None
}

/// gate 的回答：Some(true) 在线，Some(false) 离线，None 不是 gate 的回包。
fn parse_gate(g: &Gate, data: &[u8]) -> Option<bool> {
    if !envelope_ok(data, &g.match_, &[], g.checksum.as_ref(), g.length) {
        return None;
    }
    if holds(data, &g.online) {
        return Some(true);
    }
    g.offline.as_ref().is_some_and(|r| holds(data, r)).then_some(false)
}

fn padded(req: &[u8], len: usize) -> Vec<u8> {
    let mut v = req.to_vec();
    v.resize(len.max(req.len()), 0);
    v
}

/// 读输入报告，直到 accept 给出结果。原样回显的请求跳过。
fn read_inputs<T>(
    dev: &HidDevice,
    input: Report,
    read: &Read,
    echo: &[u8],
    mut accept: impl FnMut(&[u8]) -> Option<T>,
) -> Result<Option<T>, ()> {
    // 报告 ID 为 0 时，hidapi 读出来的数据不带 ID 字节
    let echo = if input.id == 0 && !echo.is_empty() { &echo[1..] } else { echo };
    let len = input.length - usize::from(input.id == 0);
    let deadline = Instant::now() + Duration::from_millis(read.timeout_ms.unwrap_or(1000));
    let mut buf = vec![0u8; len.max(1)];
    for _ in 0..read.max_reads.unwrap_or(32) {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        let n = dev.read_timeout(&mut buf, left.as_millis().max(1) as i32).map_err(|_| ())?;
        if n == 0 {
            break;
        }
        let frame = &buf[..n];
        if !echo.is_empty() && frame.len() <= echo.len() && frame == &echo[..frame.len()] {
            continue;
        }
        if let Some(t) = accept(frame) {
            return Ok(Some(t));
        }
    }
    Ok(None)
}

/// 按读法发一条请求并收回包。
fn exchange<T>(
    dev: &HidDevice,
    f: &FamilyFile,
    read: &Read,
    request: &[u8],
    mut accept: impl FnMut(&[u8]) -> Option<T>,
) -> Result<Option<T>, ()> {
    match read.transport.as_str() {
        "output" => {
            let (Some(out), Some(input)) = (f.reports.output, f.reports.input) else { return Err(()) };
            let req = padded(request, out.length);
            dev.write(&req).map_err(|_| ())?;
            read_inputs(dev, input, read, &req, accept)
        }
        "feature" | "featureGet" => {
            let Some(feat) = f.reports.feature else { return Err(()) };
            if read.transport == "feature" {
                dev.send_feature_report(&padded(request, feat.length)).map_err(|_| ())?;
            }
            let mut buf = vec![0u8; feat.length];
            buf[0] = request.first().copied().unwrap_or(feat.id);
            let n = dev.get_feature_report(&mut buf).map_err(|_| ())?;
            Ok(if n == 0 { None } else { accept(&buf[..n]) })
        }
        _ => Err(()),
    }
}

/// 执行一种读法。
fn run(dev: &HidDevice, f: &FamilyFile, read: &Read) -> Outcome {
    let take = |frame: &[u8]| parse_reply(&read.reply, frame);
    let result = if read.transport == "listen" {
        let Some(input) = f.reports.input else { return Outcome::Anomaly };
        read_inputs(dev, input, read, &[], take)
    } else {
        if let Some(g) = &read.gate {
            match exchange(dev, f, read, &g.request, |frame| parse_gate(g, frame)) {
                Ok(Some(true)) => {}
                Ok(Some(false)) => return Outcome::Asleep,
                Ok(None) => return Outcome::Silent,
                Err(()) => return Outcome::Anomaly,
            }
        }
        exchange(dev, f, read, read.request.as_deref().unwrap_or(&[]), take)
    };
    match result {
        Ok(Some(o)) => o,
        Ok(None) => Outcome::Silent,
        Err(()) => Outcome::Anomaly,
    }
}

// ---------- 驱动 ----------

/// 每台设备记住的状态（参照 myfinder families/memory.py 的读法记忆，做了简化）：
/// 记住能用的读法下次先试；读写连续出错的读法停用；上一次的读数在设备睡着时继续显示。
#[derive(Default)]
struct Memory {
    working: Option<usize>,
    failures: HashMap<usize, u32>,
    last: Option<DeviceInfo>,
}

/// 一种读法连续出错几次后停用。
const RETIRE_AFTER: u32 = 3;

impl Memory {
    /// 还没停用的读法，上次能用的排在最前。
    fn usable_reads(&self, count: usize) -> Vec<usize> {
        let mut order: Vec<usize> = self.working.into_iter().collect();
        order.extend((0..count).filter(|i| Some(*i) != self.working));
        order.retain(|i| self.failures.get(i).copied().unwrap_or(0) < RETIRE_AFTER);
        order
    }
}

pub struct Families {
    families: Vec<Family>,
    problems: Vec<String>,
    memory: HashMap<String, Memory>,
}

impl Families {
    /// 加载内置数据和用户文件夹里的 *.json。坏掉的文件跳过并记下原因。
    pub fn load(user_dir: Option<&Path>) -> Self {
        let mut families: Vec<Family> = Vec::new();
        let mut problems = Vec::new();
        let add = |text: &str, origin: String, families: &mut Vec<Family>, problems: &mut Vec<String>| match Family::parse(
            text, &origin,
        ) {
            Ok(f) if families.iter().any(|x| x.id() == f.id()) => {
                problems.push(format!("{origin}：id「{}」和已有数据重复", f.id()))
            }
            Ok(f) => families.push(f),
            Err(e) => problems.push(format!("{origin}：{e}")),
        };
        for (name, text) in BUILTIN {
            add(text, format!("内置 {name}"), &mut families, &mut problems);
        }
        if let Some(dir) = user_dir
            && let Ok(entries) = std::fs::read_dir(dir)
        {
            let mut paths: Vec<_> =
                entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
            paths.sort();
            for p in paths {
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                match std::fs::read_to_string(&p) {
                    Ok(text) => add(&text, name, &mut families, &mut problems),
                    Err(e) => problems.push(format!("{name}：读不了：{e}")),
                }
            }
        }
        Self { families, problems, memory: HashMap::new() }
    }

    pub fn families(&self) -> &[Family] {
        &self.families
    }

    /// 忘掉所有读法的失败次数：重新枚举时调用，偶发失败（设备正忙、刚插上）不会把读法永久停用。
    pub fn forget_failures(&mut self) {
        for m in self.memory.values_mut() {
            m.failures.clear();
        }
    }
}

impl Driver for Families {
    fn id(&self) -> &'static str {
        "families"
    }

    fn poll(&mut self, ctx: &Ctx) -> Vec<DeviceInfo> {
        if ctx.rescanned {
            self.forget_failures();
        }
        let mut out = Vec::new();
        let mut done: Vec<String> = Vec::new();
        for info in ctx.api.device_list() {
            for fam in &self.families {
                let Some(entry) = fam.matches(info) else { continue };
                let physical = hidpp::transport::physical_id(&info.path().to_string_lossy());
                let key = format!("{}:{:04x}{:04x}:{}", fam.file.id, entry.vendor_id, entry.product_id, short_hash(&physical));
                // 同一台设备的多个集合只读一次
                if done.contains(&key) {
                    continue;
                }
                done.push(key.clone());
                let mem = self.memory.entry(key.clone()).or_default();
                let Ok(dev) = ctx.api.open_path(info.path()) else { continue };

                // 先试上次能用的读法，再按顺序试其余没停用的
                let order = mem.usable_reads(fam.file.reads.len());
                let mut outcome = Outcome::Silent;
                for i in order {
                    let o = run(&dev, &fam.file, &fam.file.reads[i]);
                    match o {
                        Outcome::Reading(..) | Outcome::Asleep => {
                            mem.working = Some(i);
                            mem.failures.remove(&i);
                            outcome = o;
                            break;
                        }
                        Outcome::Anomaly => *mem.failures.entry(i).or_default() += 1,
                        Outcome::Silent => {}
                    }
                }

                let d = match outcome {
                    Outcome::Reading(level, charging) => {
                        let state = match charging {
                            Some(true) => ChargeState::Charging,
                            Some(false) => ChargeState::Discharging,
                            None => ChargeState::Unknown,
                        };
                        let bluetooth = matches!(info.bus_type(), BusType::Bluetooth);
                        let (name, brand, shared_note) = naming(&fam.file, entry, bluetooth);
                        let mut d = DeviceInfo::basic("families", key.clone(), name, Kind::parse(&fam.file.kind));
                        d.model = format!("{}:{:04x}{:04x}", fam.file.id, entry.vendor_id, entry.product_id);
                        d.brand = brand;
                        d.conn = if bluetooth { "蓝牙" } else { "USB / 2.4G 接收器" }.into();
                        let level_note = match fam.file.verification_level.as_deref() {
                            Some("A") => "已实机验证",
                            Some("B") => "部分验证",
                            _ => "未实机验证",
                        };
                        d.source = format!("设备数据 {}（{level_note}，{}）", fam.file.id, fam.origin);
                        if let Some(n) = shared_note {
                            d.source = format!("{}；{n}", d.source);
                        }
                        d.vid = Some(entry.vendor_id);
                        d.pid = Some(entry.product_id);
                        d.battery = Some(Battery { percent: Some(level.min(100)), level: None, state, millivolts: None });
                        d.seen_at = now();
                        mem.last = Some(d.clone());
                        Some(d)
                    }
                    // 睡着或这一轮没回应：显示上一次的读数（灰色）
                    _ => mem.last.as_ref().map(|l| DeviceInfo { online: false, ..l.clone() }),
                };
                out.extend(d);
            }
        }
        out
    }

    fn problems(&self) -> Vec<String> {
        self.problems.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_builtin_families_parse() {
        let f = Families::load(None);
        assert!(f.problems.is_empty(), "{:?}", f.problems);
        assert_eq!(f.families.len(), BUILTIN.len());
    }

    fn family(text: &str) -> FamilyFile {
        Family::parse(text, "test").unwrap().file
    }

    fn builtin(name: &str) -> FamilyFile {
        family(BUILTIN.iter().find(|(n, _)| *n == name).unwrap().1)
    }

    fn entry(f: &FamilyFile, vid: u16, pid: u16) -> &DeviceEntry {
        f.devices.iter().find(|d| d.vendor_id == vid && d.product_id == pid).unwrap()
    }

    #[test]
    fn shared_ids_get_generic_names() {
        // 3151:4011 是 AK870 和 NJ98 共用的容源接收器：不能显示成 AJAZZ AK870
        let f = builtin("rongyuan_checksum.json");
        let (name, brand, note) = naming(&f, entry(&f, 0x3151, 0x4011), false);
        assert_eq!((name.as_str(), brand.as_str()), ("2.4G 键盘", ""));
        assert!(note.unwrap().contains("AJAZZ AK870"));
        assert_eq!(naming(&f, entry(&f, 0x3151, 0x4011), true).0, "蓝牙键盘");

        let f = builtin("rongyuan_mouse.json");
        assert_eq!(naming(&f, entry(&f, 0x3151, 0x5020), false).0, "2.4G 鼠标");
        let f = builtin("eweadn_wired_identify.json");
        assert_eq!(naming(&f, entry(&f, 0x088D, 0x062E), false).0, "有线鼠标");

        // 不共用 ID 的照旧用数据里的型号名，品牌取第一个词
        let f = builtin("lofree_flow.json");
        let (name, brand, note) = naming(&f, entry(&f, 0x05AC, 0x024F), false);
        assert_eq!((name.as_str(), brand.as_str(), note), ("Lofree Flow Lite84", "Lofree", None));
    }

    #[test]
    fn shared_ids_field_and_myfinder_alias() {
        let base = |extra: &str| {
            format!(
                r#"{{"schema":1,"id":"t","name":"t","kind":"mouse",{extra}
                "devices":[{{"vendorId":"1234","productId":"5678","name":"X"}}],
                "collections":[{{"usagePage":"FF00","usage":"0001"}}],
                "reports":{{"input":{{"id":"09","length":8}}}},
                "reads":[{{"name":"r","transport":"listen","reply":{{"length":8,"match":{{"at":0,"eq":"09"}},"percent":{{"at":1,"min":1,"max":100}}}}}}]}}"#
            )
        };
        assert!(!family(&base("")).shared_ids);
        assert!(family(&base(r#""sharedIds":true,"#)).shared_ids);
        assert!(family(&base(r#""preferProductName":true,"#)).shared_ids);
    }

    #[test]
    fn listen_read_with_mask() {
        // incott_8k_passive：报告 09，第 1 字节低 7 位是电量，最高位是充电
        let f = family(BUILTIN.iter().find(|(n, _)| *n == "incott_8k_passive.json").unwrap().1);
        let reply = &f.reads[0].reply;
        assert_eq!(parse_reply(reply, &[0x09, 0x80 | 57, 0, 0, 0, 0, 0, 0]), Some(Outcome::Reading(57, Some(true))));
        assert_eq!(parse_reply(reply, &[0x09, 57, 0, 0, 0, 0, 0, 0]), Some(Outcome::Reading(57, Some(false))));
        // 帧头不对、长度不对、电量为 0（低于 min）都不算读数
        assert_eq!(parse_reply(reply, &[0x08, 57, 0, 0, 0, 0, 0, 0]), None);
        assert_eq!(parse_reply(reply, &[0x09, 57, 0]), None);
        assert_eq!(parse_reply(reply, &[0x09, 0, 0, 0, 0, 0, 0, 0]), None);
    }

    #[test]
    fn variants_pick_the_layout_and_detect_sleep() {
        // rongyuan：第 7 字节选布局，第 4/5 字节为 1 表示睡眠
        let f = family(BUILTIN.iter().find(|(n, _)| *n == "rongyuan.json").unwrap().1);
        let reply = &f.reads[0].reply;
        let mut frame = vec![0u8; 65];
        frame[7] = 0x01;
        frame[2] = 76;
        assert_eq!(parse_reply(reply, &frame), Some(Outcome::Reading(76, None)));
        frame[4] = 0x01;
        assert_eq!(parse_reply(reply, &frame), Some(Outcome::Asleep));
        frame[4] = 0;
        frame[7] = 0x02;
        frame[3] = 40;
        assert_eq!(parse_reply(reply, &frame), Some(Outcome::Reading(40, None)));
    }

    #[test]
    fn rejects_unsafe_data() {
        let ok = BUILTIN.iter().find(|(n, _)| *n == "fifine_ht6.json").unwrap().1;
        let mut v: serde_json::Value = serde_json::from_str(ok).unwrap();
        // 标准集合（键盘 0001:0006）不允许
        v["collections"][0]["usagePage"] = "0001".into();
        assert!(Family::parse(&v.to_string(), "t").err().unwrap().contains("厂商自定义"));
        // 请求首字节不是报告 ID
        let mut v: serde_json::Value = serde_json::from_str(ok).unwrap();
        v["reads"][0]["request"] = "77 65 01 00".into();
        assert!(Family::parse(&v.to_string(), "t").err().unwrap().contains("报告 ID"));
        // 不认识的字段（可能是更宽松的规则）整份拒绝
        let mut v: serde_json::Value = serde_json::from_str(ok).unwrap();
        v["reads"][0]["reply"]["anything"] = 1.into();
        assert!(Family::parse(&v.to_string(), "t").is_err());
    }

    #[test]
    fn retired_read_comes_back_after_rescan() {
        let mut f = Families::load(None);
        let mem = f.memory.entry("k".into()).or_default();
        mem.working = Some(1);
        *mem.failures.entry(0).or_default() += RETIRE_AFTER; // 读法 0 连续出错 3 次
        assert_eq!(f.memory["k"].usable_reads(2), vec![1]);
        f.forget_failures(); // 重新枚举
        assert_eq!(f.memory["k"].usable_reads(2), vec![1, 0]);
    }

    #[test]
    fn checksum_sum_and_xor() {
        let sum = Checksum { sum: Some([0, 3]), xor: None, equals: 0x06 };
        assert!(checksum_ok(&[1, 2, 3], &sum));
        let xor = Checksum { sum: None, xor: Some([0, 3]), equals: 0x00 };
        assert!(checksum_ok(&[1, 2, 3], &xor));
        assert!(!checksum_ok(&[1, 2], &xor));
    }
}
