//! 命令行冒烟测试工具：
//!   periph list                         列出所有驱动读到的设备、电量、DPI、灯区
//!   periph families                     列出内置和用户的设备数据
//!   periph dpi <数值> [--name 关键字]    设置 DPI
//!   periph led static <RRGGBB> [--name 关键字]
//!   periph led breathe <RRGGBB> [周期ms] [--name 关键字]
//!   periph led cycle [周期ms] [--name 关键字]
//!   periph led off [--name 关键字]
//! 环境变量 PERIPH_DEVICES_DIR 指定额外的设备数据文件夹。

use std::path::PathBuf;

use hidpp::battery::Battery;
use hidpp::led::Effect;
use periph::drivers::families::Families;
use periph::drivers::Driver;
use periph::{DeviceInfo, Hub, Setting};

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let name_filter = take_flag(&mut args, "--name").map(|s| s.to_lowercase());
    let user_dir = std::env::var_os("PERIPH_DEVICES_DIR").map(PathBuf::from);
    let result = match args.first().map(String::as_str) {
        Some("list") | None => hub(&user_dir).map(|mut h| list(&mut h)),
        Some("families") => {
            families(&user_dir);
            Ok(())
        }
        Some("dpi") => args
            .get(1)
            .and_then(|v| v.parse().ok())
            .ok_or("用法：periph dpi <数值>".to_string())
            .and_then(|v| apply(&user_dir, name_filter.as_deref(), Setting::Dpi(v))),
        Some("led") => parse_effect(&args[1..]).and_then(|e| apply(&user_dir, name_filter.as_deref(), Setting::Effect(e))),
        Some(other) => Err(format!("不认识的命令：{other}")),
    };
    if let Err(e) = result {
        eprintln!("错误：{e}");
        std::process::exit(1);
    }
}

fn hub(user_dir: &Option<PathBuf>) -> Result<Hub, String> {
    let h = Hub::new(user_dir.as_deref())?;
    for p in h.problems() {
        eprintln!("设备数据有问题：{p}");
    }
    Ok(h)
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

/// 对名字匹配的在线设备修改设置。
fn apply(user_dir: &Option<PathBuf>, filter: Option<&str>, setting: Setting) -> Result<(), String> {
    let mut h = hub(user_dir)?;
    let targets: Vec<DeviceInfo> =
        h.poll(true).into_iter().filter(|d| d.online && filter.is_none_or(|f| d.name.to_lowercase().contains(f))).collect();
    let mut hit = 0;
    for d in targets {
        match h.apply(&d.key, &setting) {
            Ok(()) => {
                hit += 1;
                println!("{}：已设置", d.name);
            }
            Err(e) => println!("{}：{e}", d.name),
        }
    }
    if hit == 0 { Err("没有设备执行成功".into()) } else { Ok(()) }
}

fn list(h: &mut Hub) {
    let devs = h.poll(true);
    if devs.is_empty() {
        println!("没有找到设备");
    }
    for d in devs {
        println!("[{}] {}（{}，{}）{}", d.driver, d.name, d.conn, d.key, if d.online { "" } else { " 离线" });
        println!("    来源：{}", d.source);
        match &d.battery {
            Some(b) => println!("    电量：{}", fmt_battery(b)),
            None => println!("    电量：读不到"),
        }
        if let Some(dpi) = &d.dpi {
            println!("    DPI：当前 {}，默认 {}，可选 {:?}", dpi.current, dpi.default, dpi.choices);
        }
        if let Some(r) = &d.rate {
            println!("    回报率：{} Hz，可选 {:?}", r.current, r.choices);
        }
        for z in &d.zones {
            let ids: Vec<String> = z.effects.iter().map(|e| format!("{:#06x}", e.id)).collect();
            println!("    灯区 {}（位置 {}）：效果 {}", z.zone, z.location, ids.join(" "));
        }
    }
}

fn families(user_dir: &Option<PathBuf>) {
    let f = Families::load(user_dir.as_deref());
    let mut total = 0;
    for fam in f.families() {
        total += fam.device_count();
        println!("{:<36} {} 个型号", fam.id(), fam.device_count());
    }
    println!("共 {} 份数据，{total} 个型号", f.families().len());
    for p in f.problems() {
        println!("有问题：{p}");
    }
}
