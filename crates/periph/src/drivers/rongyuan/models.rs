//! 型号表：认得的键盘。每个型号属于一个芯片方案（`family.rs`），这里只写它和方案不同的地方：
//! 设备 ID、名字、有线和接收器的 VID/PID、有哪些功能、单键灯光的矩阵。
//! 同方案的新型号只要在 [`MODELS`] 里加一条，不用改驱动代码。

use super::family::{Family, YC500};

#[derive(Clone, Copy)]
pub struct Model {
    /// 设备 ID（方案的设备信息命令读到的，来自 Keydous 驱动的设备表）
    pub id: u32,
    pub brand: &'static str,
    pub name: &'static str,
    /// 型号 id，和界面、主题里的一致
    pub model: &'static str,
    pub family: &'static Family,
    /// 插线时的 VID/PID。同一个 PID 可能对应多个型号，靠设备 ID 区分
    pub wired: &'static [(u16, u16)],
    /// 能经哪些 2.4G 接收器连（多家共用，接上的是哪把键盘要问了设备 ID 才知道）
    pub dongles: &'static [(u16, u16)],
    pub features: Features,
}

/// 型号有哪些功能。没列的就不读、也不让改。
/// 列了的功能还要看实机验证：写入会存进键盘，某种连接下没验证过写入的，只读不改（见 [`Tested`]）。
#[derive(Clone, Copy)]
pub struct Features {
    pub battery: bool,
    /// 读写回报率
    pub report_rate: bool,
    /// 整体灯效（关、常亮、呼吸、循环）
    pub effects: bool,
    /// 自定义单键灯色
    pub key_colors: Option<KeyColors>,
    /// 插线时各项功能实机验证到哪一步
    pub wired_tested: Tests,
    /// 经接收器时各项功能实机验证到哪一步
    pub dongle_tested: Tests,
}

impl Features {
    pub fn tested(&self, link: Link) -> &Tests {
        match link {
            Link::Wired => &self.wired_tested,
            Link::Dongle => &self.dongle_tested,
        }
    }
}

/// 一项功能在一种连接下实机验证到哪一步，带验证日期（方便对照提交记录）。
/// 只有 [`Tested::ReadWrite`] 才开放修改；读是安全的，没验证也照读。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tested {
    No,
    /// 读数和实物对得上
    Read(&'static str),
    /// 写入后键盘生效、读回一致
    ReadWrite(&'static str),
}

impl Tested {
    pub fn can_write(self) -> bool {
        matches!(self, Tested::ReadWrite(_))
    }
}

/// 一种连接下各项功能的验证情况。
#[derive(Clone, Copy, Debug)]
pub struct Tests {
    pub battery: Tested,
    pub report_rate: Tested,
    pub effects: Tested,
    pub key_colors: Tested,
}

/// 什么都没验证过（新型号先这样写，验证一项改一项）。
#[allow(dead_code)] // 现在只有测试里的型号用到；接新型号时用
pub const UNTESTED: Tests = Tests { battery: Tested::No, report_rate: Tested::No, effects: Tested::No, key_colors: Tested::No };

#[derive(Clone, Copy)]
pub struct KeyColors {
    /// 界面的键位数据名（`app/ui/js/keyboards/`）
    pub layout: &'static str,
    /// 键盘矩阵：第 i 项是键盘里第 i 个灯位对应的按键，0 是空位。
    /// 普通键是 `HID 键码 << 8`（即 `[0, 0, 键码, 0]`），特殊键是 4 字节编码
    pub matrix: &'static [u32],
    /// 键盘里能存几套自定义灯色
    pub slots: u8,
    /// 矩阵按列排时每列几个位置（界面没有键位数据时按它画方格）；0 表示不知道
    pub grid_rows: u8,
}

/// 认得的型号。
pub const MODELS: &[Model] = &[Model {
    id: 1021,
    brand: "Keydous",
    name: "NJ98",
    model: "keydous:nj98",
    family: &YC500,
    wired: &[(0x3151, 0x4015)],
    dongles: &[(0x3151, 0x4011)],
    features: Features {
        battery: true,
        report_rate: true,
        effects: true,
        key_colors: Some(KeyColors { layout: "nj98", matrix: &NJ98_MATRIX, slots: 5, grid_rows: 6 }),
        // 有线：2026-12-02 接入时验证（PR #10）；单键灯色 2026-12-05 验证（单键写、整张写、按备份恢复，#22）
        wired_tested: Tests {
            battery: Tested::Read("2026-12-02"),
            report_rate: Tested::ReadWrite("2026-12-02"),
            effects: Tested::ReadWrite("2026-12-02"),
            key_colors: Tested::ReadWrite("2026-12-05"),
        },
        // 2.4G：回报率、灯效 2026-12-03，单键灯色 2026-12-04（PR #16）
        dongle_tested: Tests {
            battery: Tested::Read("2026-12-03"),
            report_rate: Tested::ReadWrite("2026-12-03"),
            effects: Tested::ReadWrite("2026-12-03"),
            key_colors: Tested::ReadWrite("2026-12-04"),
        },
    },
}];

/// NJ98 的键盘矩阵。特殊键：Fn `0A 01 00 00`、计算器 `03 00 92 01`、旋钮按下和左右转 `03 00 E2|E9|EA 00`。
/// 按矩阵顺序排的事实数据，来自 Keydous 驱动里 NJ98 的默认键位表。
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

/// 怎么连到键盘。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Wired,
    Dongle,
}

/// 这个 VID/PID 是哪种连接、可能是哪些方案（同一个接收器可能被不同方案的型号共用；按表里的顺序、不重复）。
/// 方案按名字区分。
pub fn candidates(models: &'static [Model], ids: (u16, u16)) -> Vec<(Link, &'static Family)> {
    let mut out: Vec<(Link, &'static Family)> = Vec::new();
    for m in models {
        let link = if m.wired.contains(&ids) {
            Link::Wired
        } else if m.dongles.contains(&ids) {
            Link::Dongle
        } else {
            continue;
        };
        if !out.iter().any(|(l, f)| *l == link && f.name == m.family.name) {
            out.push((link, m.family));
        }
    }
    out
}

/// 按方案问到的设备 ID 找型号：ID、方案、这次连上的 VID/PID 都要对得上。
pub fn find(models: &'static [Model], family: &Family, link: Link, ids: (u16, u16), id: u32) -> Option<&'static Model> {
    models.iter().find(|m| {
        let via = if link == Link::Wired { m.wired } else { m.dongles };
        m.id == id && m.family.name == family.name && via.contains(&ids)
    })
}

#[cfg(test)]
mod tests {
    use super::super::family::Commands;
    use super::*;

    #[test]
    fn every_model_is_consistent() {
        for m in MODELS {
            // 设备 ID 不重复
            assert_eq!(MODELS.iter().filter(|o| o.id == m.id).count(), 1, "设备 ID {} 重复", m.id);
            assert!(!m.wired.is_empty() || !m.dongles.is_empty(), "{} 没有任何连接方式", m.name);
            if let Some(k) = &m.features.key_colors {
                // 矩阵装得进方案的颜色图（每键 3 字节），矩阵里没有重复的键
                assert!(k.matrix.len() * 3 <= m.family.picture.len(), "{} 的矩阵比颜色图大", m.name);
                let keys: Vec<_> = k.matrix.iter().filter(|c| **c != 0).collect();
                let mut uniq = keys.clone();
                uniq.sort_unstable();
                uniq.dedup();
                assert_eq!(keys.len(), uniq.len(), "{} 的矩阵有重复的键", m.name);
                // 套号写在选项字节的高 4 位
                assert!((1..=16).contains(&k.slots));
            }
            // 验证情况只能记在型号有的功能、有的连接上；日期写成 YYYY-MM-DD
            let has = [m.features.battery, m.features.report_rate, m.features.effects, m.features.key_colors.is_some()];
            for (link, ids) in [(Link::Wired, m.wired), (Link::Dongle, m.dongles)] {
                let t = m.features.tested(link);
                for (i, tested) in [t.battery, t.report_rate, t.effects, t.key_colors].into_iter().enumerate() {
                    if !has[i] || ids.is_empty() {
                        assert_eq!(tested, Tested::No, "{} 没有第 {i} 项功能或这种连接，却记了验证", m.name);
                    }
                    if let Tested::Read(d) | Tested::ReadWrite(d) = tested {
                        let ok = d.len() == 10
                            && d.chars().enumerate().all(|(j, c)| if j == 4 || j == 7 { c == '-' } else { c.is_ascii_digit() });
                        assert!(ok, "{} 的验证日期 {d} 不是 YYYY-MM-DD", m.name);
                    }
                }
                // 电量只读，没有「写」
                assert!(!matches!(t.battery, Tested::ReadWrite(_)), "{} 的电量不能写", m.name);
            }
        }
    }

    /// docs/DEVICES.md 的验证表一行：型号、连接、电量、回报率、灯效、单键灯色。
    fn doc_row(m: &Model, link: Link) -> Option<String> {
        let ids = if link == Link::Wired { m.wired } else { m.dongles };
        if ids.is_empty() {
            return None;
        }
        let ids: Vec<String> = ids.iter().map(|(v, p)| format!("{v:04X}:{p:04X}")).collect();
        let via = if link == Link::Wired { "有线" } else { "2.4G 接收器" };
        let t = m.features.tested(link);
        let cell = |has: bool, tested: Tested| match (has, tested) {
            (false, _) => "—".to_string(),
            (true, Tested::No) => "未验证".to_string(),
            (true, Tested::Read(d)) => format!("读（{d}）"),
            (true, Tested::ReadWrite(d)) => format!("读写（{d}）"),
        };
        Some(format!(
            "| {} {} | {via} {} | {} | {} | {} | {} |",
            m.brand,
            m.name,
            ids.join("、"),
            cell(m.features.battery, t.battery),
            cell(m.features.report_rate, t.report_rate),
            cell(m.features.effects, t.effects),
            cell(m.features.key_colors.is_some(), t.key_colors),
        ))
    }

    #[test]
    fn verification_table_in_docs_matches_the_models() {
        let doc = include_str!("../../../../../docs/DEVICES.md");
        let start = doc.find("<!-- 容源验证表开始").expect("docs/DEVICES.md 里没有容源验证表");
        let end = doc[start..].find("<!-- 容源验证表结束").expect("验证表没有结束标记") + start;
        let in_doc: Vec<&str> =
            doc[start..end].lines().map(str::trim).filter(|l| l.starts_with("| ") && !l.starts_with("| 型号")).collect();
        let rows: Vec<String> =
            MODELS.iter().flat_map(|m| [doc_row(m, Link::Wired), doc_row(m, Link::Dongle)]).flatten().collect();
        assert_eq!(in_doc, rows, "docs/DEVICES.md 的验证表和型号表不一致，按型号表的顺序改成右边这样");
    }

    /// 假设的另一个方案：命令号和 yc500 不同。
    const OTHER: Family = Family {
        name: "test",
        cmd: Commands {
            info: 0x90,
            battery: 0x91,
            get_rate: 0x92,
            set_rate: 0x12,
            get_light: 0x93,
            set_light: 0x13,
            get_picture: 0x94,
            set_key_color: 0x15,
            set_picture: 0x16,
            dongle_status: 0xF7,
            dongle_fetch: 0xFC,
        },
        ..YC500
    };

    /// 测试用型号表：NJ98、一把同方案的新键盘（只有电量）、一把别的方案的键盘，三把共用一个接收器。
    static TABLE: [Model; 3] = [
        MODELS[0],
        Model {
            id: 2000,
            brand: "Test",
            name: "新键盘",
            model: "test:new",
            family: &YC500,
            wired: &[(0x3151, 0x5000)],
            dongles: &[(0x3151, 0x4011)],
            features: Features {
                battery: true,
                report_rate: false,
                effects: false,
                key_colors: None,
                wired_tested: UNTESTED,
                dongle_tested: UNTESTED,
            },
        },
        Model {
            id: 3000,
            brand: "Test",
            name: "别的方案",
            model: "test:other",
            family: &OTHER,
            wired: &[],
            dongles: &[(0x3151, 0x4011)],
            features: Features {
                battery: true,
                report_rate: false,
                effects: false,
                key_colors: None,
                wired_tested: UNTESTED,
                dongle_tested: UNTESTED,
            },
        },
    ];

    #[test]
    fn a_new_model_of_a_known_family_is_just_a_table_entry() {
        // 共用的接收器：两个方案都要试，顺序同表里
        let c = candidates(&TABLE, (0x3151, 0x4011));
        assert_eq!(c.len(), 2);
        assert_eq!((c[0].0, c[0].1.name, c[1].1.name), (Link::Dongle, "yc500", "test"));
        // 新键盘插线和经接收器都认得出来
        assert_eq!(candidates(&TABLE, (0x3151, 0x5000)).len(), 1);
        assert_eq!(find(&TABLE, &YC500, Link::Wired, (0x3151, 0x5000), 2000).map(|m| m.name), Some("新键盘"));
        assert_eq!(find(&TABLE, &YC500, Link::Dongle, (0x3151, 0x4011), 2000).map(|m| m.name), Some("新键盘"));
        assert_eq!(find(&TABLE, &YC500, Link::Dongle, (0x3151, 0x4011), 1021).map(|m| m.name), Some("NJ98"));
        // 对不上的不认：方案不对、VID/PID 不是它的、设备 ID 不认识
        assert!(find(&TABLE, &YC500, Link::Dongle, (0x3151, 0x4011), 3000).is_none());
        assert!(find(&TABLE, &OTHER, Link::Dongle, (0x3151, 0x4011), 3000).is_some());
        assert!(find(&TABLE, &YC500, Link::Wired, (0x3151, 0x4015), 2000).is_none());
        assert!(find(&TABLE, &YC500, Link::Wired, (0x3151, 0x4015), 9999).is_none());
        // 不认识的 VID/PID 一个方案都不试
        assert!(candidates(&TABLE, (0x046D, 0xC547)).is_empty());
    }
}
