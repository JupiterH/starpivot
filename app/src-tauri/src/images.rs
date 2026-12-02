//! 每台设备自己选的图片和 3D 模型（参考 BatteryHub 的 custom_icon：用户选文件，读不了就回到内置的）。
//!
//! 文件复制到数据目录（图片在 `device-images/`，模型在 `device-models/`），
//! `index.json` 记录「设备 key → 文件名」。文件名带时间戳，换了之后界面不会拿到缓存的旧文件。
//! 按文件开头的字节判断格式，不看扩展名：图片只接受 PNG / JPEG / GIF / WebP（不接受 SVG），
//! 模型只接受二进制 glTF 2.0（.glb）。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// 存的是什么。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Image,
    Model,
}

impl Kind {
    /// 单个文件最大多少字节。
    pub fn max_bytes(self) -> usize {
        match self {
            Kind::Image => 8 * 1024 * 1024,
            Kind::Model => 50 * 1024 * 1024,
        }
    }

    fn sniff(self, bytes: &[u8]) -> Result<&'static str, String> {
        match self {
            Kind::Image => sniff(bytes).ok_or_else(|| "只支持 PNG、JPEG、GIF、WebP 图片".into()),
            Kind::Model => sniff_model(bytes).ok_or_else(|| "只支持 .glb 格式的 3D 模型（glTF 2.0 二进制）".into()),
        }
    }
}

/// 二进制 glTF：开头是 "glTF"，接着是小端的版本号 2。
pub fn sniff_model(bytes: &[u8]) -> Option<&'static str> {
    (bytes.len() >= 12 && &bytes[0..4] == b"glTF" && bytes[4..8] == 2u32.to_le_bytes()).then_some("glb")
}

/// 按文件头判断图片格式，返回扩展名；不是支持的格式返回 None。
pub fn sniff(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("gif")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

/// 设备 key 只允许可见 ASCII，长度有限（key 由各驱动生成，这里再防一道）。
pub fn valid_key(key: &str) -> bool {
    !key.is_empty() && key.len() <= 200 && key.chars().all(|c| c.is_ascii_graphic())
}

pub struct Store {
    dir: PathBuf,
    kind: Kind,
}

impl Store {
    pub fn new(dir: PathBuf) -> Self {
        Self::of(dir, Kind::Image)
    }

    pub fn of(dir: PathBuf, kind: Kind) -> Self {
        Self { dir, kind }
    }

    fn index_path(&self) -> PathBuf {
        self.dir.join("index.json")
    }

    fn index(&self) -> BTreeMap<String, String> {
        std::fs::read(self.index_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn save_index(&self, index: &BTreeMap<String, String>) -> Result<(), String> {
        let tmp = self.dir.join("index.json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(index).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, self.index_path()).map_err(|e| e.to_string())
    }

    /// 全部设备图：设备 key → 图片的绝对路径。文件丢了的条目跳过。
    pub fn all(&self) -> BTreeMap<String, String> {
        self.index()
            .into_iter()
            .filter_map(|(k, f)| {
                let p = self.dir.join(&f);
                p.is_file().then(|| (k, p.to_string_lossy().into_owned()))
            })
            .collect()
    }

    /// 保存一台设备的图片或模型，替换旧的。返回新文件的绝对路径。
    pub fn set(&self, key: &str, bytes: &[u8]) -> Result<String, String> {
        if !valid_key(key) {
            return Err("设备标识不对".into());
        }
        let max = self.kind.max_bytes();
        if bytes.len() > max {
            return Err(format!("文件太大了（最多 {} MB）", max / 1024 / 1024));
        }
        let ext = self.kind.sniff(bytes)?;
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        let name = format!("{}-{}.{ext}", periph::model::short_hash(key), unique_stamp());
        std::fs::write(self.dir.join(&name), bytes).map_err(|e| e.to_string())?;
        let mut index = self.index();
        if let Some(old) = index.insert(key.to_string(), name.clone()) {
            remove_quietly(&self.dir, &old);
        }
        self.save_index(&index)?;
        Ok(self.dir.join(name).to_string_lossy().into_owned())
    }

    /// 删掉一台设备的图片，回到默认图。
    pub fn clear(&self, key: &str) -> Result<(), String> {
        let mut index = self.index();
        if let Some(old) = index.remove(key) {
            remove_quietly(&self.dir, &old);
            self.save_index(&index)?;
        }
        Ok(())
    }
}

/// 文件名里的时间戳：毫秒加一个进程内递增的序号。
/// 只用秒的话，同一秒内给同一台设备换两次，新旧文件同名，新文件会被当成旧文件删掉。
fn unique_stamp() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    format!("{ms}-{}", SEQ.fetch_add(1, Ordering::Relaxed))
}

/// 只删索引里记录的、就在这个文件夹里的文件（文件名不能带路径）。
fn remove_quietly(dir: &Path, name: &str) {
    if !name.contains(['/', '\\']) && !name.contains("..") {
        let _ = std::fs::remove_file(dir.join(name));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0];

    #[test]
    fn sniffs_formats() {
        assert_eq!(sniff(PNG), Some("png"));
        assert_eq!(sniff(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("jpg"));
        assert_eq!(sniff(b"GIF89a...."), Some("gif"));
        assert_eq!(sniff(b"RIFF\0\0\0\0WEBPVP8 "), Some("webp"));
        assert_eq!(sniff(b"<svg xmlns="), None);
        assert_eq!(sniff(b""), None);
        let mut glb = b"glTF".to_vec();
        glb.extend_from_slice(&2u32.to_le_bytes());
        glb.extend_from_slice(&[0; 4]);
        assert_eq!(sniff_model(&glb), Some("glb"));
        assert_eq!(sniff_model(b"glTF\x01\0\0\0\0\0\0\0"), None); // glTF 1.0 不支持
        assert_eq!(sniff_model(PNG), None);
    }

    #[test]
    fn model_store_rejects_images() {
        let dir = std::env::temp_dir().join(format!("starpivot-models-{}", std::process::id()));
        let s = Store::of(dir.clone(), Kind::Model);
        assert!(s.set("sony:abc", PNG).is_err());
        let mut glb = b"glTF".to_vec();
        glb.extend_from_slice(&2u32.to_le_bytes());
        glb.extend_from_slice(&[0; 8]);
        assert!(s.set("sony:abc", &glb).unwrap().ends_with(".glb"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn set_replace_and_clear() {
        let dir = std::env::temp_dir().join(format!("starpivot-images-{}", std::process::id()));
        let s = Store::new(dir.clone());
        let first = s.set("logitech:1234ABCD", PNG).unwrap();
        assert!(Path::new(&first).is_file());
        assert_eq!(s.all().get("logitech:1234ABCD"), Some(&first));
        // 紧接着换图（不等待，同一毫秒内也不能同名）：新文件在、旧文件删掉、索引指向新文件
        let second = s.set("logitech:1234ABCD", &[0xFF, 0xD8, 0xFF, 0xE0]).unwrap();
        assert!(second.ends_with(".jpg") && Path::new(&second).is_file() && !Path::new(&first).exists());
        assert_eq!(s.all().get("logitech:1234ABCD"), Some(&second));
        // 同一格式连续换两次也一样
        let third = s.set("logitech:1234ABCD", &[0xFF, 0xD8, 0xFF, 0xE1]).unwrap();
        assert!(Path::new(&third).is_file() && !Path::new(&second).exists());
        assert_eq!(s.all().get("logitech:1234ABCD"), Some(&third));
        // 不是图片、key 不对都拒绝
        assert!(s.set("logitech:1234ABCD", b"hello").is_err());
        assert!(s.set("bad key", PNG).is_err());
        s.clear("logitech:1234ABCD").unwrap();
        assert!(s.all().is_empty() && !Path::new(&third).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
