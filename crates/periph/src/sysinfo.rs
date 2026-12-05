//! 系统版本，写进诊断信息。只读版本号，不读机器名、用户名这类个人信息。

/// 例如「Windows 11 25H2（26300.7171）」「macOS 26.1」；读不到时只给系统名。
pub fn os_version() -> String {
    imp::os_version().unwrap_or_else(|| std::env::consts::OS.to_string())
}

#[cfg(windows)]
mod imp {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::{HSTRING, PCWSTR};

    const KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";

    fn string(name: &str) -> Option<String> {
        let mut buf = [0u16; 128];
        let mut len = std::mem::size_of_val(&buf) as u32;
        let (key, value) = (HSTRING::from(KEY), HSTRING::from(name));
        let r = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(key.as_ptr()),
                PCWSTR(value.as_ptr()),
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&mut len),
            )
        };
        if r.is_err() {
            return None;
        }
        let chars = (len as usize / 2).min(buf.len());
        Some(String::from_utf16_lossy(&buf[..chars]).trim_end_matches('\0').to_string()).filter(|s| !s.is_empty())
    }

    fn dword(name: &str) -> Option<u32> {
        let mut v = 0u32;
        let mut len = 4u32;
        let (key, value) = (HSTRING::from(KEY), HSTRING::from(name));
        let r = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(key.as_ptr()),
                PCWSTR(value.as_ptr()),
                RRF_RT_REG_DWORD,
                None,
                Some((&mut v as *mut u32).cast()),
                Some(&mut len),
            )
        };
        r.is_ok().then_some(v)
    }

    pub fn os_version() -> Option<String> {
        let build = string("CurrentBuildNumber")?;
        // 注册表的 ProductName 在 Windows 11 上仍写 Windows 10，按内部版本号区分
        let name = if build.parse::<u32>().is_ok_and(|b| b >= 22000) { "Windows 11" } else { "Windows 10" };
        let display = string("DisplayVersion").map(|v| format!(" {v}")).unwrap_or_default();
        let ubr = dword("UBR").map(|u| format!(".{u}")).unwrap_or_default();
        Some(format!("{name}{display}（{build}{ubr}）"))
    }
}

#[cfg(target_os = "macos")]
mod imp {
    pub fn os_version() -> Option<String> {
        let out = std::process::Command::new("sw_vers").arg("-productVersion").output().ok()?;
        let v = String::from_utf8(out.stdout).ok()?;
        Some(format!("macOS {}", v.trim())).filter(|_| out.status.success())
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    pub fn os_version() -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn os_version_is_not_empty() {
        let v = super::os_version();
        println!("{v}");
        assert!(!v.is_empty());
    }
}
