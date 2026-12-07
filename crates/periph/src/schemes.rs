//! 灯光方案库和自定义灯色的套名，存在星枢数据目录的 `light-schemes.json`。
//!
//! * **方案**：星枢本地保存的灯光，数量不限、可以命名。内容（灯效、每键颜色）由界面决定，这里原样存取；
//!   单键方案带上键位数据名（`layout`），只给同一种键盘用。
//! * **套名**：键盘里存的几套自定义灯色（槽位）各起的名字，按设备 key 存。键盘本身存不了名字。
//!
//! 每次改动都整份写盘（先写临时文件再改名，写到一半断电也不会留下半个文件）。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// 名字最长几个字（方案名、套名一样）。
pub const MAX_NAME: usize = 40;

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
    use serde_json::json;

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
