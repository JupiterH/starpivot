//! 命令行冒烟测试工具：
//!   periph list                         列出所有驱动读到的设备、电量、DPI、灯区
//!   periph families                     列出内置和用户的设备数据
//!   periph diagnostics                  打印诊断信息（和界面「复制诊断信息」一样，会向设备发只读查询）
//!   periph dpi <数值> [--name 关键字]    设置 DPI
//!   periph rate <Hz> [--name 关键字]     设置回报率
//!   periph led static <RRGGBB> [--name 关键字]
//!   periph led breathe <RRGGBB> [周期ms] [--name 关键字]
//!   periph led cycle [周期ms] [--name 关键字]
//!   periph led off [--name 关键字]
//!   periph custom <第几套 1–N> <亮度 0–4> [--name 关键字]   切到自定义灯色
//!   periph keys [--name 关键字]           列出当前这套自定义灯色里有颜色的键
//!   periph paint <第几套 1–N> <键码> <RRGGBB> [--name 关键字]   须先切到目标套，再改一个键的颜色（键码同界面键位数据）
//! 环境变量 PERIPH_DEVICES_DIR 指定额外的设备数据文件夹。

use std::path::PathBuf;

use hidpp::battery::Battery;
use hidpp::led::Effect;
use periph::drivers::Driver;
use periph::drivers::families::Families;
use periph::{DeviceInfo, Hub, Setting};

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let name_filter = match take_flag(&mut args, "--name") {
        Ok(v) => v.map(|s| s.to_lowercase()),
        Err(e) => {
            eprintln!("错误：{e}");
            std::process::exit(2);
        }
    };
    let user_dir = std::env::var_os("PERIPH_DEVICES_DIR").map(PathBuf::from);
    let result = match args.first().map(String::as_str) {
        Some("list") | None => hub(&user_dir).map(|mut h| list(&mut h)),
        Some("diagnostics") => hub(&user_dir).map(|mut h| {
            h.poll(true);
            print!("{}", h.diagnostics(concat!(env!("CARGO_PKG_VERSION"), "（命令行）")));
        }),
        Some("families") => {
            families(&user_dir);
            Ok(())
        }
        Some("dpi") => args
            .get(1)
            .and_then(|v| v.parse().ok())
            .ok_or("用法：periph dpi <数值>".to_string())
            .and_then(|v| apply(&user_dir, name_filter.as_deref(), Setting::Dpi(v))),
        Some("rate") => args
            .get(1)
            .and_then(|v| v.parse().ok())
            .ok_or("用法：periph rate <Hz>".to_string())
            .and_then(|v| apply(&user_dir, name_filter.as_deref(), Setting::ReportRate(v))),
        Some("led") => parse_effect(&args[1..]).and_then(|e| apply(&user_dir, name_filter.as_deref(), Setting::Effect(e))),
        Some("custom") => match (args.get(1).and_then(|v| v.parse::<u8>().ok()), args.get(2).and_then(|v| v.parse().ok())) {
            (Some(n), Some(brightness)) if n >= 1 => {
                apply(&user_dir, name_filter.as_deref(), Setting::CustomLight { slot: n - 1, brightness })
            }
            _ => Err("用法：periph custom <第几套，从 1 起> <亮度 0–4>".into()),
        },
        Some("keys") => keys(&user_dir, name_filter.as_deref()),
        Some("paint") => {
            match (args.get(1).and_then(|v| v.parse::<u8>().ok()), args.get(2).and_then(|v| v.parse().ok()), args.get(3)) {
                (Some(n), Some(code), Some(c)) if n >= 1 => parse_rgb(c).and_then(|rgb| {
                    let colors = vec![periph::KeyColor { code, rgb }];
                    apply(&user_dir, name_filter.as_deref(), Setting::KeyColors { slot: n - 1, colors })
                }),
                _ => Err("用法：periph paint <第几套，从 1 起> <键码> <RRGGBB>".into()),
            }
        }
        Some(other) => Err(format!("不认识的命令：{other}")),
    };
    if let Err(e) = result {
        eprintln!("错误：{e}");
        std::process::exit(1);
    }
}

/// 列出正在用自定义灯色的键盘里，当前这一套有颜色的键。
fn keys(user_dir: &Option<PathBuf>, filter: Option<&str>) -> Result<(), String> {
    let mut h = hub(user_dir)?;
    let targets: Vec<DeviceInfo> = h
        .poll(true)
        .into_iter()
        .filter(|d| d.online && d.key_lighting.is_some() && filter.is_none_or(|f| d.name.to_lowercase().contains(f)))
        .collect();
    if targets.is_empty() {
        return Err("没有支持单键灯光的在线键盘".into());
    }
    for d in targets {
        let kl = d.key_lighting.as_ref().unwrap();
        if !kl.active {
            println!("{}：当前不是自定义灯色（先 periph custom <套号> <亮度>）", d.name);
            continue;
        }
        let colors = h.key_colors(&d.key, kl.slot)?;
        let lit: Vec<String> = colors
            .iter()
            .filter(|c| c.rgb != [0, 0, 0])
            .map(|c| format!("{}:{:02X}{:02X}{:02X}", c.code, c.rgb[0], c.rgb[1], c.rgb[2]))
            .collect();
        println!(
            "{}：自定义第 {} 套，亮度 {}，{} 个键里 {} 个有颜色",
            d.name,
            kl.slot + 1,
            kl.brightness,
            colors.len(),
            lit.len()
        );
        println!("  {}", lit.join(" "));
    }
    Ok(())
}

fn hub(user_dir: &Option<PathBuf>) -> Result<Hub, String> {
    let h = Hub::new(user_dir.as_deref())?;
    for p in h.problems() {
        eprintln!("设备数据有问题：{p}");
    }
    Ok(h)
}

/// 取出 `flag 值` 这一对参数。没有这个参数返回 Ok(None)；有参数没给值时报错，不静默忽略。
fn take_flag(args: &mut Vec<String>, flag: &str) -> Result<Option<String>, String> {
    let Some(i) = args.iter().position(|a| a == flag) else { return Ok(None) };
    args.remove(i);
    if i < args.len() && !args[i].starts_with("--") {
        Ok(Some(args.remove(i)))
    } else {
        Err(format!("{flag} 后面要跟一个值，例如 {flag} pro"))
    }
}

/// 颜色：去掉 # 后必须正好 6 位十六进制（RRGGBB），否则报错，不截断成别的颜色。
fn parse_rgb(s: &str) -> Result<[u8; 3], String> {
    let hex = s.trim_start_matches('#');
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!("颜色格式不对：{s}（要 6 位十六进制，例如 ff0000）"));
    }
    let v = u32::from_str_radix(hex, 16).map_err(|_| format!("颜色格式不对：{s}"))?;
    Ok([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

fn parse_effect(a: &[String]) -> Result<Effect, String> {
    // 周期：没写就用默认值；写了但不是数字就报错，不悄悄用默认值
    let ms = |i: usize, d: u16| -> Result<u16, String> {
        match a.get(i) {
            None => Ok(d),
            Some(s) => s.parse().map_err(|_| format!("周期要写毫秒数（例如 4000），收到：{s}")),
        }
    };
    match a.first().map(String::as_str) {
        Some("off") => Ok(Effect::Off),
        Some("static") => Ok(Effect::Static { rgb: parse_rgb(a.get(1).ok_or("缺颜色")?)? }),
        Some("breathe") => {
            Ok(Effect::Breathe { rgb: parse_rgb(a.get(1).ok_or("缺颜色")?)?, period_ms: ms(2, 4000)?, intensity: 100 })
        }
        Some("cycle") => Ok(Effect::Cycle { period_ms: ms(1, 10000)?, intensity: 100 }),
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
    let dynamic = h.dynamic_lighting();
    for d in devs {
        println!("[{}] {}（{}，{}）{}", d.driver, d.name, d.conn, d.key, if d.online { "" } else { " 离线" });
        println!("    来源：{}", d.source);
        if let Some(n) = &d.notice {
            println!("    提示：{}", n.text);
        }
        match &d.battery {
            Some(b) => println!("    电量：{}", fmt_battery(b)),
            None => println!("    电量：读不到"),
        }
        if let Some(dpi) = &d.dpi {
            println!("    DPI：当前 {}，默认 {}，可选 {:?}", dpi.current, dpi.default, dpi.choices);
        }
        if let Some(r) = &d.rate {
            if r.writable {
                println!("    回报率：{} Hz，可选 {:?}", r.current, r.choices);
            } else {
                println!("    回报率：{} Hz（板载配置模式，由鼠标里存的配置决定，不能从这里改）", r.current);
            }
        }
        for z in &d.zones {
            let ids: Vec<String> = z.effects.iter().map(|e| format!("{:#06x}", e.id)).collect();
            println!("    灯区 {}（位置 {}）：效果 {}", z.zone, z.location, ids.join(" "));
        }
        if let Some(e) = &d.effect {
            println!("    当前灯效：{e:?}");
        }
        if let Some(kl) = d.key_lighting.as_ref().filter(|kl| kl.active) {
            println!("    当前灯效：自定义灯色第 {} 套，亮度 {}", kl.slot + 1, kl.brightness);
        }
        if dynamic.contains(&d.key) {
            println!("    Windows 动态光效正在管这台设备的灯光");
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

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn rgb_must_be_six_hex_digits() {
        assert_eq!(parse_rgb("#ff8000").unwrap(), [0xFF, 0x80, 0x00]);
        assert!(parse_rgb("ff0000ff").is_err());
        assert!(parse_rgb("fff").is_err());
        assert!(parse_rgb("gg0000").is_err());
    }

    #[test]
    fn bad_period_is_an_error() {
        assert!(matches!(parse_effect(&args(&["breathe", "00ff00"])).unwrap(), Effect::Breathe { period_ms: 4000, .. }));
        assert!(matches!(parse_effect(&args(&["cycle", "8000"])).unwrap(), Effect::Cycle { period_ms: 8000, .. }));
        assert!(parse_effect(&args(&["breathe", "00ff00", "slow"])).is_err());
        assert!(parse_effect(&args(&["cycle", "-1"])).is_err());
    }

    #[test]
    fn flag_without_value_is_an_error() {
        let mut a = args(&["dpi", "800", "--name", "pro"]);
        assert_eq!(take_flag(&mut a, "--name").unwrap().as_deref(), Some("pro"));
        assert_eq!(a, args(&["dpi", "800"]));
        assert!(take_flag(&mut args(&["dpi", "800", "--name"]), "--name").is_err());
        assert!(take_flag(&mut args(&["list", "--name", "--other"]), "--name").is_err());
        assert_eq!(take_flag(&mut args(&["list"]), "--name").unwrap(), None);
    }
}
