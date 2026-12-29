//! Windows「动态光效」（设置 → 个性化 → 动态光效）有没有在管某台设备的灯。只读，不改系统设置。
//!
//! 判断分两步，两步都成立才算：
//!
//! 1. **设备支持动态光效**：它在系统里有一个 HID LampArray 集合（用途页 0x59、用途 0x01，微软 `LampArray`
//!    接口也是按这个枚举的）。罗技鼠标的这个集合是罗技的服务另外建的虚拟设备，VID 是 046D，
//!    PID 是鼠标的无线产品 ID（G Pro Wireless 是 4079），和接收器的 PID 不一样，所以两个 PID 都要比。
//! 2. **动态光效是开着的**：总开关 `HKCU\Software\Microsoft\Lighting` 的 `AmbientLightingEnabled` 不为 0，
//!    而且这台设备自己的开关（`Devices\<设备实例>` 下的同名值）没有关掉。
//!
//! 微软没有公开「现在是谁在控制灯光」的接口：`LampArray.IsAvailable` 说的是**本进程**能不能控制，不能拿来判断。
//! 注册表这个值微软也没有写进文档，依据是系统设置页的处理模块（SettingsHandlers_Lighting.dll）和
//! Windows.Devices.Lights.dll 都在用它。所以读不到、或者和预期不一样时一律当成「没在管」，不提示。

use hidapi::HidApi;

use crate::model::DeviceInfo;

const USAGE_PAGE_LIGHTING: u16 = 0x59;
const USAGE_LAMP_ARRAY: u16 = 0x01;

const KEY: &str = r"Software\Microsoft\Lighting";
const ENABLED: &str = "AmbientLightingEnabled";

/// 系统里的一个 LampArray 集合。
struct Lamp {
    vid: u16,
    pid: u16,
    /// HID 设备接口路径，例如 `\\?\HID#...#{4d1e55b2-...}`
    path: String,
}

fn lamps(api: &HidApi) -> Vec<Lamp> {
    api.device_list()
        .filter(|i| i.usage_page() == USAGE_PAGE_LIGHTING && i.usage() == USAGE_LAMP_ARRAY)
        .map(|i| Lamp { vid: i.vendor_id(), pid: i.product_id(), path: i.path().to_string_lossy().into_owned() })
        .collect()
}

/// 动态光效管着这个集合吗。`read` 读 HKCU 下的一个 DWORD（键、值名），没有就是 None。
fn enabled(lamp: &Lamp, read: &impl Fn(&str, &str) -> Option<u32>) -> bool {
    if read(KEY, ENABLED).is_none_or(|v| v == 0) {
        return false;
    }
    // 设备自己的子键名就是接口路径去掉开头的 \\?\；没有子键说明没单独设过，跟着总开关走
    let instance = lamp.path.trim_start_matches(r"\\?\");
    read(&format!(r"{KEY}\Devices\{instance}"), ENABLED) != Some(0)
}

fn controlled(devices: &[DeviceInfo], lamps: &[Lamp], read: impl Fn(&str, &str) -> Option<u32>) -> Vec<String> {
    let on: Vec<&Lamp> = lamps.iter().filter(|l| enabled(l, &read)).collect();
    devices
        .iter()
        .filter(|d| on.iter().any(|l| d.vid == Some(l.vid) && (d.pid == Some(l.pid) || d.wpid == Some(l.pid))))
        .map(|d| d.key.clone())
        .collect()
}

/// 灯光正由 Windows 动态光效管着的设备（key）。不是 Windows 时总是空的。
pub(crate) fn controlled_devices(api: &HidApi, devices: &[DeviceInfo]) -> Vec<String> {
    controlled(devices, &lamps(api), crate::sysinfo::user_dword)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Kind;

    const PATH: &str = r"\\?\HID#HID_DEVICE_SYSTEM_VHF#8&3022681e&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
    const SUBKEY: &str =
        r"Software\Microsoft\Lighting\Devices\HID#HID_DEVICE_SYSTEM_VHF#8&3022681e&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";

    fn dev(key: &str, vid: u16, pid: u16, wpid: Option<u16>) -> DeviceInfo {
        let mut d = DeviceInfo::basic("logitech", key.into(), key.into(), Kind::Mouse);
        (d.vid, d.pid, d.wpid) = (Some(vid), Some(pid), wpid);
        d
    }

    /// 接收器（C539）后面的 G Pro Wireless（无线 PID 4079）和一把没有 LampArray 的键盘。
    fn check(global: Option<u32>, device: Option<u32>) -> Vec<String> {
        let devices = [dev("gpw", 0x046D, 0xC539, Some(0x4079)), dev("nj98", 0x3151, 0x4011, None)];
        let lamps = [Lamp { vid: 0x046D, pid: 0x4079, path: PATH.into() }];
        controlled(&devices, &lamps, |key, name| {
            assert_eq!(name, ENABLED);
            match key {
                KEY => global,
                SUBKEY => device,
                other => panic!("读了别的键：{other}"),
            }
        })
    }

    #[test]
    fn only_the_device_with_a_lamp_array_is_reported() {
        assert_eq!(check(Some(1), Some(1)), ["gpw"]);
        // 设备没单独设过：跟着总开关
        assert_eq!(check(Some(1), None), ["gpw"]);
    }

    #[test]
    fn switched_off_globally_or_for_the_device_is_not_reported() {
        assert!(check(Some(0), Some(1)).is_empty());
        assert!(check(Some(1), Some(0)).is_empty());
        // 没有这个值（Windows 10、旧版 Windows 11）：不知道，不提示
        assert!(check(None, Some(1)).is_empty());
    }

    #[test]
    fn wired_devices_match_by_their_own_pid() {
        let lamps = [Lamp { vid: 0x046D, pid: 0xC088, path: PATH.into() }];
        let on = |d: DeviceInfo| controlled(&[d], &lamps, |_, _| Some(1)).len();
        assert_eq!(on(dev("wired", 0x046D, 0xC088, None)), 1);
        // 只是厂商相同、型号不同的设备不算
        assert_eq!(on(dev("m650", 0x046D, 0xC548, Some(0xB02A))), 0);
        // PID 碰巧相同、厂商不同的也不算
        assert_eq!(on(dev("other", 0x3151, 0xC088, None)), 0);
    }
}
