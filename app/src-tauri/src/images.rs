//! 每台设备自己选的图片（参考 BatteryHub 的 custom_icon：用户选文件，读不了就回到内置图）。
//!
//! 图片复制到数据目录的 `device-images/`，`index.json` 记录「设备 key → 文件名」。
//! 文件名带时间戳，换图后界面不会拿到浏览器缓存的旧图。
//! 只接受 PNG / JPEG / GIF / WebP，按文件开头的字节判断格式，不看扩展名；不接受 SVG。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// 单张图片最大多少字节。
pub const MAX_BYTES: usize = 8 * 1024 * 1024;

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
}

impl Store {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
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

    /// 保存一台设备的图片，替换旧的。返回新图片的绝对路径。
    pub fn set(&self, key: &str, bytes: &[u8]) -> Result<String, String> {
        if !valid_key(key) {
            return Err("设备标识不对".into());
        }
        if bytes.len() > MAX_BYTES {
            return Err(format!("图片太大了（最多 {} MB）", MAX_BYTES / 1024 / 1024));
        }
        let ext = sniff(bytes).ok_or("只支持 PNG、JPEG、GIF、WebP 图片")?;
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        let name = format!("{}-{}.{ext}", periph::model::short_hash(key), periph::model::now());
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
    }

    #[test]
    fn set_replace_and_clear() {
        let dir = std::env::temp_dir().join(format!("starpivot-images-{}", std::process::id()));
        let s = Store::new(dir.clone());
        let first = s.set("logitech:1234ABCD", PNG).unwrap();
        assert!(Path::new(&first).is_file());
        assert_eq!(s.all().get("logitech:1234ABCD"), Some(&first));
        // 换图：旧文件删掉（文件名带秒级时间戳，等一秒保证新旧不同名）
        std::thread::sleep(std::time::Duration::from_millis(1100));
        let second = s.set("logitech:1234ABCD", &[0xFF, 0xD8, 0xFF, 0xE0]).unwrap();
        assert!(second.ends_with(".jpg") && !Path::new(&first).exists());
        // 不是图片、key 不对都拒绝
        assert!(s.set("logitech:1234ABCD", b"hello").is_err());
        assert!(s.set("bad key", PNG).is_err());
        s.clear("logitech:1234ABCD").unwrap();
        assert!(s.all().is_empty() && !Path::new(&second).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
