//! 灯光方案库和自定义灯色的套名，存在星枢数据目录的 `light-schemes.json`。
//!
//! * **方案**：星枢本地保存的灯光，数量不限、可以命名。内容（灯效、每键颜色）由界面决定，这里原样存取；
//!   单键方案带上键位数据名（`layout`），只给同一种键盘用。
//! * **套名**：键盘里存的几套自定义灯色（槽位）各起的名字，按设备 key 存。键盘本身存不了名字。
//!
//! 每次改动都整份写盘（先写临时文件再改名，写到一半断电也不会留下半个文件）。
//!
//! **导出的文件**（[`Library::export`] / [`Library::import`]）是给用户搬到别的电脑、分享给别人的，格式：
//!
//! ```json
//! { "format": "starpivot-light-schemes", "version": 1,
//!   "schemes": [
//!     { "name": "全红", "body": { "kind": "effect", "effect": "static", "color": "#ff0000", "period": 4000, "bright": 100 } },
//!     { "name": "樱花", "layout": "nj98", "body": { "kind": "keys", "keys": { "41": "#ff88aa" }, "brightness": 3 } } ] }
//! ```
//!
//! 文件可能是别人给的，所以导入时每个方案的内容都要检查；有一处不对整个文件都不导入，方案库不动。
//! 导入只往库里加，不改、不删已有的方案。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// 名字最长几个字（方案名、套名一样）。
pub const MAX_NAME: usize = 40;

const FORMAT: &str = "starpivot-light-schemes";
const FORMAT_VERSION: u64 = 1;
/// 导入文件的上限：再大就不是星枢导出的方案文件了。
const MAX_IMPORT_BYTES: usize = 4 * 1024 * 1024;
const MAX_IMPORT_SCHEMES: usize = 1000;
const MAX_KEYS: usize = 1024;

/// 导入的结果。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Imported {
    /// 新加进库里的方案
    pub added: Vec<Scheme>,
    /// 库里已经有一模一样的（名字、键位、内容都相同），跳过了几个
    pub skipped: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scheme {
    pub id: String,
    pub name: String,
    /// 单键方案：键位数据名（例如 "nj98"）；灯效方案为 None
    #[serde(default)]
    pub layout: Option<String>,
    /// 方案内容，界面定的结构，这里不解析
    pub body: serde_json::Value,
    /// 保存时间（Unix 秒）
    pub created: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Data {
    /// 下一个方案的编号：只增不减，删掉的方案编号不会再用
    #[serde(default)]
    next: u64,
    #[serde(default)]
    schemes: Vec<Scheme>,
    /// 设备 key → 每一套的名字（没起名的是 null）
    #[serde(default)]
    slot_names: BTreeMap<String, Vec<Option<String>>>,
}

pub struct Library {
    path: PathBuf,
    data: Data,
}

/// 去掉首尾空白、限制长度；空名字返回 None。
fn clean(name: &str) -> Option<String> {
    let n: String = name.trim().chars().take(MAX_NAME).collect();
    (!n.is_empty()).then_some(n)
}

/// 导入文件里的一个方案，检查过了。
#[derive(Debug, PartialEq)]
struct Incoming {
    name: String,
    layout: Option<String>,
    body: Value,
}

/// "#rrggbb"，统一成小写。
fn hex_color(v: &Value) -> Option<String> {
    let s = v.as_str()?;
    let digits = s.strip_prefix('#')?;
    (digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit())).then(|| s.to_ascii_lowercase())
}

/// 范围内的整数。
fn int(v: &Value, range: std::ops::RangeInclusive<u64>) -> Option<u64> {
    v.as_u64().filter(|n| range.contains(n))
}

/// 检查方案内容，只留认识的字段（和界面 lightdraft.js 的 schemeBody 一致）。
fn check_body(body: &Value, has_layout: bool) -> Result<Value, String> {
    let field = |k: &str| body.get(k).unwrap_or(&Value::Null);
    match field("kind").as_str() {
        Some("effect") => {
            if has_layout {
                return Err("灯效方案不该有键位（layout）".into());
            }
            let effect = field("effect")
                .as_str()
                .filter(|e| ["off", "static", "breathe", "cycle"].contains(e))
                .ok_or("灯效（effect）不认识")?;
            let color = hex_color(field("color")).ok_or("颜色（color）要写成 #rrggbb")?;
            let period = int(field("period"), 0..=u64::from(u16::MAX)).ok_or("周期（period）要是 0–65535 毫秒")?;
            let bright = int(field("bright"), 0..=100).ok_or("亮度（bright）要是 0–100")?;
            Ok(json!({ "kind": "effect", "effect": effect, "color": color, "period": period, "bright": bright }))
        }
        Some("keys") => {
            if !has_layout {
                return Err("单键方案缺少键位（layout）".into());
            }
            let keys = field("keys").as_object().ok_or("缺少每键颜色（keys）")?;
            if keys.len() > MAX_KEYS {
                return Err("键太多了".into());
            }
            let mut out = Map::new();
            for (code, color) in keys {
                let code: u32 = code.parse().map_err(|_| format!("键码「{code}」不是数字"))?;
                let color = hex_color(color).ok_or_else(|| format!("键 {code} 的颜色要写成 #rrggbb"))?;
                out.insert(code.to_string(), color.into());
            }
            let brightness = int(field("brightness"), 0..=4).ok_or("亮度（brightness）要是 0–4")?;
            Ok(json!({ "kind": "keys", "keys": out, "brightness": brightness }))
        }
        _ => Err("方案类型（kind）不认识".into()),
    }
}

/// 解析并检查一个导出文件。有一处不对就整个报错。
fn parse_import(text: &str) -> Result<Vec<Incoming>, String> {
    if text.len() > MAX_IMPORT_BYTES {
        return Err("文件太大，不像是灯光方案".into());
    }
    // 有的编辑器保存时会在开头加 BOM
    let file: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|_| "这个文件不是灯光方案（不是完整的 JSON，可能损坏了）")?;
    if file.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err("这个文件不是星枢导出的灯光方案".into());
    }
    match file.get("version").and_then(Value::as_u64) {
        Some(FORMAT_VERSION) => {}
        Some(v) if v > FORMAT_VERSION => return Err("这个文件是更新版本的星枢导出的，先升级星枢再导入".into()),
        _ => return Err("文件的版本号不对，可能损坏了".into()),
    }
    let schemes = file.get("schemes").and_then(Value::as_array).ok_or("文件里没有方案列表，可能损坏了")?;
    if schemes.is_empty() {
        return Err("文件里一个方案都没有".into());
    }
    if schemes.len() > MAX_IMPORT_SCHEMES {
        return Err(format!("文件里的方案太多了（最多 {MAX_IMPORT_SCHEMES} 个）"));
    }
    schemes
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let name = s.get("name").and_then(Value::as_str).and_then(clean);
            let at = match &name {
                Some(n) => format!("第 {} 个方案「{n}」", i + 1),
                None => format!("第 {} 个方案", i + 1),
            };
            let name = name.ok_or_else(|| format!("{at}没有名字"))?;
            let layout = match s.get("layout") {
                None | Some(Value::Null) => None,
                Some(Value::String(l)) => Some(l.clone()),
                Some(_) => return Err(format!("{at}：键位（layout）的写法不对")),
            };
            let body = check_body(s.get("body").unwrap_or(&Value::Null), layout.is_some()).map_err(|e| format!("{at}：{e}"))?;
            Ok(Incoming { name, layout, body })
        })
        .collect()
}

impl Library {
    /// 打开方案库。文件不存在是空库；文件坏了改名成 `.bad` 留着，当成空库（不让一个坏文件挡住整个灯光页）。
    /// 文件在、但这一下读不了（被同步盘、杀毒软件占着，没有权限）报错，不当成空库：
    /// 当成空库的话，下一次保存会把原来的方案和套名整份覆盖掉。
    pub fn open(path: &Path) -> Result<Self, String> {
        let data = match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                eprintln!("方案库 {} 读不出来（{e}），另存为 .bad，从空库开始", path.display());
                let _ = std::fs::rename(path, path.with_extension("json.bad"));
                Data::default()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Data::default(),
            Err(e) => return Err(format!("方案库现在读不了（{e}），稍后再试")),
        };
        Ok(Self { path: path.to_owned(), data })
    }

    pub fn list(&self) -> &[Scheme] {
        &self.data.schemes
    }

    /// 存一个新方案，返回它（带编号）。
    pub fn create(&mut self, name: &str, layout: Option<String>, body: serde_json::Value, now: u64) -> Result<Scheme, String> {
        let name = clean(name).ok_or("方案名不能为空")?;
        self.data.next += 1;
        let scheme = Scheme { id: format!("s{}", self.data.next), name, layout, body, created: now };
        self.data.schemes.push(scheme.clone());
        self.save()?;
        Ok(scheme)
    }

    pub fn rename(&mut self, id: &str, name: &str) -> Result<(), String> {
        let name = clean(name).ok_or("方案名不能为空")?;
        self.find(id)?.name = name;
        self.save()
    }

    /// 用新内容覆盖一个方案（名字不变）。
    pub fn update(&mut self, id: &str, body: serde_json::Value) -> Result<(), String> {
        self.find(id)?.body = body;
        self.save()
    }

    pub fn delete(&mut self, id: &str) -> Result<(), String> {
        let before = self.data.schemes.len();
        self.data.schemes.retain(|s| s.id != id);
        if self.data.schemes.len() == before {
            return Err("找不到这个方案（可能已经删掉了）".into());
        }
        self.save()
    }

    /// 全部方案写成导出文件的内容。方案编号、保存时间和键盘套名只在这台电脑上有意义，不写进去。
    pub fn export(&self) -> Result<String, String> {
        if self.data.schemes.is_empty() {
            return Err("还没有方案可以导出".into());
        }
        let schemes: Vec<Value> = self
            .data
            .schemes
            .iter()
            .map(|s| match &s.layout {
                Some(l) => json!({ "name": s.name, "layout": l, "body": s.body }),
                None => json!({ "name": s.name, "body": s.body }),
            })
            .collect();
        serde_json::to_string_pretty(&json!({ "format": FORMAT, "version": FORMAT_VERSION, "schemes": schemes }))
            .map_err(|e| e.to_string())
    }

    /// 把导出文件里的方案加进库里。已经有一模一样的跳过；同名但内容不同的都留下，新来的名字后面加编号。
    /// 文件有问题、或者没存上时报错，库保持原样。
    pub fn import(&mut self, text: &str, now: u64) -> Result<Imported, String> {
        let incoming = parse_import(text)?;
        let (next, len) = (self.data.next, self.data.schemes.len());
        let mut skipped = 0;
        for i in incoming {
            // 库里的方案可能是界面直接存的，颜色大小写、多余字段不一定和检查过的一样，按同样的规则整理后再比
            let same = |s: &Scheme| {
                s.layout == i.layout && (s.body == i.body || check_body(&s.body, s.layout.is_some()).is_ok_and(|b| b == i.body))
            };
            if self.data.schemes.iter().any(|s| s.name == i.name && same(s)) {
                skipped += 1;
                continue;
            }
            let name = self.free_name(&i.name);
            self.data.next += 1;
            let id = format!("s{}", self.data.next);
            self.data.schemes.push(Scheme { id, name, layout: i.layout, body: i.body, created: now });
        }
        let added = self.data.schemes[len..].to_vec();
        if !added.is_empty()
            && let Err(e) = self.save()
        {
            self.data.schemes.truncate(len);
            self.data.next = next;
            return Err(e);
        }
        Ok(Imported { added, skipped })
    }

    /// 没被用过的名字：重名时加「 (2)」「 (3)」……，太长就截短原名。
    fn free_name(&self, name: &str) -> String {
        let used = |n: &str| self.data.schemes.iter().any(|s| s.name == n);
        if !used(name) {
            return name.to_string();
        }
        (2..)
            .map(|k| {
                let tail = format!(" ({k})");
                let head: String = name.chars().take(MAX_NAME - tail.chars().count()).collect();
                format!("{}{tail}", head.trim_end())
            })
            .find(|n| !used(n))
            .unwrap_or_else(|| name.to_string())
    }

    /// 一台键盘各套的名字，按套号排；没起名的是 None。
    pub fn slot_names(&self, device: &str) -> Vec<Option<String>> {
        self.data.slot_names.get(device).cloned().unwrap_or_default()
    }

    /// 给第 `slot` 套（从 0 起）起名；空名字表示去掉名字。
    pub fn set_slot_name(&mut self, device: &str, slot: u8, name: &str) -> Result<(), String> {
        let names = self.data.slot_names.entry(device.to_owned()).or_default();
        let i = usize::from(slot);
        if names.len() <= i {
            names.resize(i + 1, None);
        }
        names[i] = clean(name);
        // 末尾没名字的去掉，一个名字都没有的设备整条去掉
        while names.last() == Some(&None) {
            names.pop();
        }
        if names.is_empty() {
            self.data.slot_names.remove(device);
        }
        self.save()
    }

    fn find(&mut self, id: &str) -> Result<&mut Scheme, String> {
        self.data.schemes.iter_mut().find(|s| s.id == id).ok_or_else(|| "找不到这个方案（可能已经删掉了）".to_string())
    }

    fn save(&self) -> Result<(), String> {
        let bytes = serde_json::to_vec_pretty(&self.data).map_err(|e| e.to_string())?;
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, bytes).and_then(|_| std::fs::rename(&tmp, &self.path)).map_err(|e| format!("方案没存上：{e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 每个测试一个空目录。
    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("periph-schemes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("light-schemes.json")
    }

    #[test]
    fn create_list_rename_delete_and_read_back_from_disk() {
        let path = temp("crud");
        let mut lib = Library::open(&path).unwrap();
        assert!(lib.list().is_empty());
        let a = lib.create("  樱花  ", Some("nj98".into()), json!({ "keys": { "41": "#ff88aa" } }), 100).unwrap();
        let b = lib.create("全红", None, json!({ "effect": "static", "color": "#ff0000" }), 200).unwrap();
        assert_eq!(a.name, "樱花"); // 首尾空白去掉
        assert_ne!(a.id, b.id);
        lib.rename(&a.id, "樱花 2").unwrap();
        // 每一步都马上存盘：改名后立刻重开就能看到
        assert_eq!(Library::open(&path).unwrap().list()[0].name, "樱花 2");
        lib.delete(&b.id).unwrap();

        // 重新打开（相当于重启星枢）：改名和删除都在
        let lib = Library::open(&path).unwrap();
        let names: Vec<_> = lib.list().iter().map(|s| (s.name.as_str(), s.layout.as_deref())).collect();
        assert_eq!(names, [("樱花 2", Some("nj98"))]);
        assert_eq!(lib.list()[0].body, json!({ "keys": { "41": "#ff88aa" } }));
        assert_eq!(lib.list()[0].created, 100);
    }

    #[test]
    fn deleted_ids_are_not_reused() {
        let path = temp("ids");
        let mut lib = Library::open(&path).unwrap();
        let a = lib.create("一", None, json!({}), 0).unwrap();
        lib.delete(&a.id).unwrap();
        let b = Library::open(&path).unwrap().create("二", None, json!({}), 0).unwrap();
        assert_ne!(a.id, b.id);
    }

    #[test]
    fn empty_names_and_missing_schemes_are_errors() {
        let path = temp("errors");
        let mut lib = Library::open(&path).unwrap();
        assert!(lib.create("   ", None, json!({}), 0).is_err());
        let a = lib.create("一", None, json!({}), 0).unwrap();
        assert!(lib.rename(&a.id, "").is_err());
        assert!(lib.rename("s999", "x").is_err());
        assert!(lib.delete("s999").is_err());
        // 名字太长截断到 MAX_NAME 个字
        lib.rename(&a.id, &"长".repeat(60)).unwrap();
        assert_eq!(lib.list()[0].name.chars().count(), MAX_NAME);
    }

    #[test]
    fn update_replaces_the_body_and_keeps_the_name() {
        let path = temp("update");
        let mut lib = Library::open(&path).unwrap();
        let a = lib.create("一", None, json!({ "v": 1 }), 0).unwrap();
        lib.update(&a.id, json!({ "v": 2 })).unwrap();
        let lib = Library::open(&path).unwrap();
        assert_eq!((lib.list()[0].name.as_str(), &lib.list()[0].body), ("一", &json!({ "v": 2 })));
    }

    #[test]
    fn slot_names_survive_a_restart() {
        let path = temp("slots");
        let mut lib = Library::open(&path).unwrap();
        lib.set_slot_name("rongyuan:1021", 2, " 游戏 ").unwrap();
        lib.set_slot_name("rongyuan:1021", 0, "办公").unwrap();
        lib.set_slot_name("other", 1, "x").unwrap();
        lib.set_slot_name("other", 1, "").unwrap(); // 清空名字

        let lib = Library::open(&path).unwrap();
        assert_eq!(lib.slot_names("rongyuan:1021"), [Some("办公".into()), None, Some("游戏".into())]);
        assert!(lib.slot_names("other").is_empty());
        assert!(lib.slot_names("没见过的键盘").is_empty());
    }

    #[test]
    fn a_file_that_cannot_be_read_right_now_is_an_error_not_an_empty_library() {
        // 读的时候出错（这里用一个同名目录代替被占用的文件）：报错，不当成空库，免得下一次保存把它盖掉
        let path = temp("unreadable");
        std::fs::create_dir_all(&path).unwrap();
        assert!(Library::open(&path).is_err());
        assert!(path.is_dir());
    }

    fn keys_body() -> Value {
        json!({ "kind": "keys", "keys": { "41": "#ff88aa", "167837696": "#00ff00" }, "brightness": 3 })
    }

    fn effect_body(color: &str) -> Value {
        json!({ "kind": "effect", "effect": "breathe", "color": color, "period": 4000, "bright": 80 })
    }

    /// 一个只有一个方案的导出文件，`patch` 改坏它。
    fn file_with(patch: impl FnOnce(&mut Value)) -> String {
        let mut f = json!({ "format": FORMAT, "version": 1, "schemes": [{ "name": "一", "body": effect_body("#ff0000") }] });
        patch(&mut f);
        f.to_string()
    }

    #[test]
    fn exported_schemes_can_be_imported_on_another_computer() {
        let mut a = Library::open(&temp("export-a")).unwrap();
        a.create("樱花", Some("nj98".into()), keys_body(), 100).unwrap();
        a.create("呼吸红", None, effect_body("#ff0000"), 200).unwrap();
        // 没有键位数据的键盘存的方案，layout 是空字符串
        a.create("方格", Some(String::new()), keys_body(), 300).unwrap();
        a.set_slot_name("rongyuan:1021", 0, "办公").unwrap();
        let text = a.export().unwrap();
        assert!(!text.contains("rongyuan"), "设备标识和套名不该写进导出文件");

        let path = temp("export-b");
        let mut b = Library::open(&path).unwrap();
        let got = b.import(&text, 999).unwrap();
        assert_eq!((got.added.len(), got.skipped), (3, 0));
        // 存盘了，重开还在；内容和原来一样
        let b = Library::open(&path).unwrap();
        let brief = |l: &Library| l.list().iter().map(|s| (s.name.clone(), s.layout.clone(), s.body.clone())).collect::<Vec<_>>();
        assert_eq!(brief(&a), brief(&b));
        assert!(b.list().iter().all(|s| s.created == 999));
    }

    #[test]
    fn import_only_adds_and_skips_what_is_already_there() {
        let path = temp("import-merge");
        let mut lib = Library::open(&path).unwrap();
        let old = lib.create("呼吸", None, effect_body("#FF0000"), 1).unwrap();
        let text = json!({ "format": FORMAT, "version": 1, "schemes": [
            { "name": "呼吸", "body": effect_body("#ff0000") },   // 一样（只是颜色大小写不同）：跳过
            { "name": "呼吸", "body": effect_body("#0000ff") },   // 同名、内容不同：加编号
            { "name": "呼吸", "body": effect_body("#00ff00") },
        ] })
        .to_string();
        let got = lib.import(&text, 2).unwrap();
        assert_eq!(got.skipped, 1);
        let names: Vec<_> = lib.list().iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["呼吸", "呼吸 (2)", "呼吸 (3)"]);
        assert_eq!(lib.list()[0], old, "原有的方案不能动");
        let ids: std::collections::HashSet<_> = lib.list().iter().map(|s| &s.id).collect();
        assert_eq!(ids.len(), 3);
        // 全都已经有了：什么都不加
        assert_eq!(lib.import(&lib.export().unwrap(), 3).unwrap(), Imported { added: vec![], skipped: 3 });
    }

    #[test]
    fn numbered_names_stay_within_the_length_limit() {
        let mut lib = Library::open(&temp("import-long")).unwrap();
        let long = "长".repeat(MAX_NAME);
        lib.create(&long, None, effect_body("#ff0000"), 0).unwrap();
        let text = file_with(|f| f["schemes"][0]["name"] = json!(long));
        let mut other = lib.import(&text, 0).unwrap();
        assert_eq!(other.skipped, 1);
        let text = file_with(|f| f["schemes"][0] = json!({ "name": long, "body": effect_body("#0000ff") }));
        other = lib.import(&text, 0).unwrap();
        assert_eq!(other.added[0].name.chars().count(), MAX_NAME);
        assert!(other.added[0].name.ends_with(" (2)"));
    }

    #[test]
    fn bad_files_are_errors_and_leave_the_library_alone() {
        let path = temp("import-bad");
        let mut lib = Library::open(&path).unwrap();
        lib.create("原有", None, effect_body("#123456"), 1).unwrap();
        let before = std::fs::read(&path).unwrap();
        assert_eq!(lib.import(&file_with(|_| {}), 0).map(|i| i.added.len()), Ok(1), "没改坏的文件应该能导入");
        lib.delete("s2").unwrap();
        let on_disk = std::fs::read(&path).unwrap();

        let good = file_with(|_| {});
        let bad = [
            ("空文件", String::new()),
            ("不是 JSON", "樱花".into()),
            ("截断的文件", good[..good.len() - 5].to_string()),
            ("别的 JSON", "[1, 2]".into()),
            ("方案库文件本身", String::from_utf8(before).unwrap()),
            ("没有版本号", file_with(|f| f["version"] = Value::Null)),
            ("更新的版本", file_with(|f| f["version"] = json!(2))),
            ("没有方案", file_with(|f| f["schemes"] = json!([]))),
            ("方案列表写错", file_with(|f| f["schemes"] = json!({}))),
            ("名字是空的", file_with(|f| f["schemes"][0]["name"] = json!("  "))),
            ("没有内容", file_with(|f| f["schemes"][0]["body"] = Value::Null)),
            ("类型不认识", file_with(|f| f["schemes"][0]["body"]["kind"] = json!("script"))),
            ("灯效不认识", file_with(|f| f["schemes"][0]["body"]["effect"] = json!("rainbow"))),
            ("颜色写错", file_with(|f| f["schemes"][0]["body"]["color"] = json!("url(x)"))),
            ("颜色不是 ASCII", file_with(|f| f["schemes"][0]["body"]["color"] = json!("#红红"))),
            ("周期是负数", file_with(|f| f["schemes"][0]["body"]["period"] = json!(-1))),
            ("周期太长", file_with(|f| f["schemes"][0]["body"]["period"] = json!(70000))),
            ("亮度超出", file_with(|f| f["schemes"][0]["body"]["bright"] = json!(101))),
            ("灯效方案带键位", file_with(|f| f["schemes"][0]["layout"] = json!("nj98"))),
            ("单键方案没有键位", file_with(|f| f["schemes"][0]["body"] = keys_body())),
            (
                "键码不是数字",
                file_with(|f| {
                    f["schemes"][0] = json!({ "name": "一", "layout": "nj98", "body": { "kind": "keys", "keys": { "A": "#ff0000" }, "brightness": 1 } });
                }),
            ),
            // 前面的方案是好的，后面有一个坏的：一个都不导入
            ("一好一坏", file_with(|f| f["schemes"].as_array_mut().unwrap().push(json!({ "name": "坏" })))),
        ];
        for (what, text) in bad {
            assert!(lib.import(&text, 5).is_err(), "{what}：应该报错");
            assert_eq!(lib.list().len(), 1, "{what}：库不该变");
            assert_eq!(std::fs::read(&path).unwrap(), on_disk, "{what}：文件不该变");
        }
    }

    #[test]
    fn import_that_cannot_be_saved_changes_nothing() {
        let path = temp("import-unsaved");
        let mut lib = Library::open(&path).unwrap();
        lib.create("原有", None, effect_body("#123456"), 1).unwrap();
        // 临时文件的位置被一个目录占着，写不进去
        std::fs::create_dir_all(path.with_extension("json.tmp")).unwrap();
        assert!(lib.import(&file_with(|_| {}), 5).is_err());
        assert_eq!(lib.list().len(), 1);
        assert_eq!(Library::open(&path).unwrap().list().len(), 1);
    }

    #[test]
    fn exporting_an_empty_library_is_an_error() {
        assert!(Library::open(&temp("export-empty")).unwrap().export().is_err());
    }

    #[test]
    fn a_broken_file_starts_empty_and_is_kept_aside() {
        let path = temp("broken");
        std::fs::write(&path, b"{ not json").unwrap();
        let mut lib = Library::open(&path).unwrap();
        assert!(lib.list().is_empty());
        assert!(path.with_extension("json.bad").exists());
        lib.create("一", None, json!({}), 0).unwrap();
        assert_eq!(Library::open(&path).unwrap().list().len(), 1);
    }
}
