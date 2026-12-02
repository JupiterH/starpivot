//! 命令行冒烟测试工具：
//!   periph list                         列出在线设备、电量、DPI、灯区
//!   periph dpi <数值> [--name 关键字]    设置 DPI
//!   periph led static <RRGGBB> [--name 关键字]
//!   periph led breathe <RRGGBB> [周期ms] [--name 关键字]
//!   periph led cycle [周期ms] [--name 关键字]
//!   periph led off [--name 关键字]

use hidpp::battery::Battery;
use hidpp::device::{Device, Transport};
use hidpp::led::Effect;
use hidpp::transport::{discover, HidTransport};

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let name_filter = take_flag(&mut args, "--name").map(|s| s.to_lowercase());
    let result = match args.first().map(String::as_str) {
        Some("list") | None => list(),
        Some("dpi") => args.get(1).and_then(|v| v.parse().ok()).ok_or("用法：periph dpi <数值>".into()).and_then(|v| {
            for_each(name_filter.as_deref(), |d| d.set_dpi(v).map(|_| format!("DPI 已设为 {v}")))
        }),
        Some("led") => parse_effect(&args[1..]).and_then(|e| {
            for_each(name_filter.as_deref(), |d| {
                let zones = d.led_zones()?;
                for z in &zones {
                    d.set_effect(z, &e)?;
                }
                Ok(format!("{} 个灯区已设置", zones.len()))
            })
        }),
        Some(other) => Err(format!("不认识的命令：{other}")),
    };
    if let Err(e) = result {
        eprintln!("错误：{e}");
        std::process::exit(1);
    }
}

fn take_flag(args: &mut Vec<String>, flag: &str) -> Option<String> {
    let i = args.iter().position(|a| a == flag)?;
    args.remove(i);
    (i < args.len()).then(|| args.remove(i))
}

fn parse_rgb(s: &str) -> Result<[u8; 3], String> {
    let v = u32::from_str_radix(s.trim_start_matches('#'), 16).map_err(|_| format!("颜色格式不对：{s}"))?;
    Ok([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

fn parse_effect(a: &[String]) -> Result<Effect, String> {
    let ms = |i: usize, d: u16| a.get(i).and_then(|s| s.parse().ok()).unwrap_or(d);
    match a.first().map(String::as_str) {
        Some("off") => Ok(Effect::Off),
        Some("static") => Ok(Effect::Static { rgb: parse_rgb(a.get(1).ok_or("缺颜色")?)? }),
        Some("breathe") => {
            Ok(Effect::Breathe { rgb: parse_rgb(a.get(1).ok_or("缺颜色")?)?, period_ms: ms(2, 4000), intensity: 100 })
        }
        Some("cycle") => Ok(Effect::Cycle { period_ms: ms(1, 10000), intensity: 100 }),
        _ => Err("用法：periph led static|breathe|cycle|off ...".into()),
    }
}

fn fmt_battery(b: &Battery) -> String {
    let mut s = match (b.percent, b.level) {
        (Some(p), _) => format!("{p}%"),
        (None, Some(l)) => format!("{l:?}"),
        _ => "未知".into(),
    };
    s += &format!(" {:?}", b.state);
    if let Some(mv) = b.millivolts {
        s += &format!(" ({mv} mV)");
    }
    s
}

/// 对每个在线设备执行操作；--name 过滤设备名。
fn for_each(
    filter: Option<&str>,
    mut f: impl FnMut(&mut Device<HidTransport>) -> hidpp::device::Result<String>,
) -> Result<(), String> {
    let mut hit = 0;
    for ep in discover().map_err(|e| e.to_string())? {
        for idx in ep.online_devices() {
            let mut d = Device::new(&ep.transport, idx);
            let name = d.name().unwrap_or_else(|_| ep.transport.product.clone());
            if filter.is_some_and(|f| !name.to_lowercase().contains(f)) {
                continue;
            }
            match f(&mut d) {
                Ok(msg) => {
                    hit += 1;
                    println!("{name}：{msg}");
                }
                Err(hidpp::device::Error::Unsupported(id)) => println!("{name}：跳过（不支持 0x{id:04X}）"),
                Err(e) => println!("{name}：失败，{e}"),
            }
        }
    }
    if hit == 0 { Err("没有设备执行成功".into()) } else { Ok(()) }
}

fn list() -> Result<(), String> {
    let eps = discover().map_err(|e| e.to_string())?;
    if eps.is_empty() {
        println!("没找到罗技 HID++ 接口（接收器没插，或设备没连上）");
    }
    for ep in &eps {
        let t = &ep.transport;
        println!(
            "[{}] {} (046d:{:04x}){}",
            if ep.is_receiver { "接收器" } else { "直连" },
            t.product,
            t.product_id,
            if t.long_only() { " 仅长报文" } else { "" }
        );
        let online = ep.online_devices();
        if online.is_empty() {
            println!("  （没有在线设备）");
        }
        for idx in online {
            let mut d = Device::new(t, idx);
            let ver = d.ping().map(|(a, b)| format!("{a}.{b}")).unwrap_or_default();
            println!("  #{idx:02X} {}  HID++ {ver}", d.name().unwrap_or_else(|e| format!("（名字读取失败：{e}）")));
            match d.battery() {
                Ok(b) => println!("    电量：{}", fmt_battery(&b)),
                Err(e) => println!("    电量：{e}"),
            }
            match d.dpi() {
                Ok((c, cur, def)) => println!("    DPI：当前 {cur}，默认 {def}，可选 {c:?}"),
                Err(e) => println!("    DPI：{e}"),
            }
            match d.led_zones() {
                Ok(zs) => {
                    for z in zs {
                        let ids: Vec<String> = z.effects.iter().map(|e| format!("{:#06x}", e.id)).collect();
                        println!("    灯区 {}（位置 {}）：效果 {}", z.zone, z.location, ids.join(" "));
                    }
                }
                Err(e) => println!("    灯光：{e}"),
            }
        }
    }
    Ok(())
}
