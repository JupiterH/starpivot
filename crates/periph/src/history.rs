//! 电量历史和剩余时间估算（思路来自 BatteryHub 的 history.rs / stats.rs，代码为自行编写）。
//!
//! * 只存真实读数：电量或充电状态变化时记一个点，没变化时最多每 10 分钟记一个；保留 7 天。
//! * 超过 30 分钟没读到（程序没开、电脑关机、设备断开），下一个点标成新一段的开始，
//!   画图和估算都不会把中间没测量的时间连起来。
//! * 剩余时间：当前这段放电里至少降了 5% 且跨度超过 1 小时，就按这段的速度算；
//!   否则用过去 7 天所有满足条件的放电段的平均速度；数据不够就不估算。
//!   充电时同理估算充满还要多久（门槛低一些：升 3%、跨度 10 分钟），当前这段不够时同样用过去的平均速度。
//! * 存成 JSON，先写临时文件再改名，崩溃不会留下半个文件。

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use hidpp::battery::ChargeState;
use serde::{Deserialize, Serialize};

use crate::model::DeviceInfo;

/// 保留多久。
pub const KEEP_SECS: u64 = 7 * 24 * 3600;
/// 电量没变化时最多多久记一个点。
pub const STEP_SECS: u64 = 600;
/// 两个点相隔超过这么久就算断开，下一个点开始新的一段。
pub const GAP_SECS: u64 = 30 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point {
    /// Unix 秒。
    pub t: u64,
    pub pct: u8,
    /// 在充电（含已充满但还插着）。
    pub chg: bool,
    /// 这一段的第一个点（前面有没测量的空白）。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub start: bool,
}

/// 剩余时间估算。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Estimate {
    /// 放电时：还能用多少分钟；充电时：还要多少分钟充满。
    pub minutes: u32,
    pub charging: bool,
    /// true 表示按当前这段的速度算的；false 表示按过去几天的平均速度算的。
    pub current: bool,
}

#[derive(Default, Serialize, Deserialize)]
struct File {
    version: u32,
    series: HashMap<String, Vec<Point>>,
}

#[derive(Default)]
pub struct History {
    series: HashMap<String, Vec<Point>>,
    path: Option<PathBuf>,
    dirty: bool,
}

impl History {
    /// 只在内存里的历史（测试、命令行用）。
    pub fn in_memory() -> Self {
        Self::default()
    }

    /// 从文件加载；文件不存在或坏了就从空的开始。
    pub fn load(path: &Path) -> Self {
        let series =
            std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<File>(&b).ok()).map(|f| f.series).unwrap_or_default();
        Self { series, path: Some(path.to_path_buf()), dirty: false }
    }

    /// 记录这一轮的读数。只记在线、有百分比的设备。
    pub fn record(&mut self, devs: &[DeviceInfo]) {
        for d in devs {
            let (true, Some(b)) = (d.online, d.battery.as_ref()) else { continue };
            let Some(pct) = b.percent else { continue };
            let chg = matches!(b.state, ChargeState::Charging | ChargeState::Full);
            self.push(&d.key, Point { t: d.seen_at, pct, chg, start: false });
        }
        self.prune(crate::model::now());
    }

    /// 加一个点（按上面的规则决定记不记）。
    pub fn push(&mut self, key: &str, mut p: Point) {
        let s = self.series.entry(key.to_string()).or_default();
        match s.last() {
            None => p.start = true,
            Some(last) if p.t <= last.t => return,
            Some(last) if p.t - last.t > GAP_SECS => p.start = true,
            Some(last) if last.pct == p.pct && last.chg == p.chg && p.t - last.t < STEP_SECS => return,
            Some(_) => {}
        }
        s.push(p);
        self.dirty = true;
    }

    fn prune(&mut self, now: u64) {
        let cutoff = now.saturating_sub(KEEP_SECS);
        for s in self.series.values_mut() {
            let before = s.len();
            s.retain(|p| p.t >= cutoff);
            if s.len() != before {
                self.dirty = true;
                if let Some(first) = s.first_mut() {
                    first.start = true;
                }
            }
        }
        // 7 天没出现的设备整个忘掉
        let before = self.series.len();
        self.series.retain(|_, s| !s.is_empty());
        self.dirty |= self.series.len() != before;
    }

    /// 写回文件（有变化时）。
    pub fn save(&mut self) {
        let Some(path) = &self.path else { return };
        if !self.dirty {
            return;
        }
        let file = File { version: 1, series: self.series.clone() };
        let Ok(bytes) = serde_json::to_vec(&file) else { return };
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, bytes).and_then(|_| std::fs::rename(&tmp, path)).is_ok() {
            self.dirty = false;
        } else {
            eprintln!("电量历史写入失败：{}", path.display());
        }
    }

    /// 某台设备 `since` 之后的点。
    pub fn points(&self, key: &str, since: u64) -> Vec<Point> {
        let Some(s) = self.series.get(key) else { return Vec::new() };
        let mut out: Vec<Point> = s.iter().copied().filter(|p| p.t >= since).collect();
        if let Some(first) = out.first_mut() {
            first.start = true;
        }
        out
    }

    /// 估算剩余时间（放电）或充满时间（充电）。
    pub fn estimate(&self, key: &str) -> Option<Estimate> {
        estimate(self.series.get(key)?)
    }
}

/// 把点切成「同一段、同一充电状态」的连续区间。
fn runs(points: &[Point]) -> Vec<&[Point]> {
    let mut out = Vec::new();
    let mut begin = 0;
    for i in 1..=points.len() {
        let split = i == points.len() || points[i].start || points[i].chg != points[i - 1].chg;
        if split {
            out.push(&points[begin..i]);
            begin = i;
        }
    }
    out
}

/// (变化的百分点, 小时)。放电时变化取下降量，充电时取上升量。
fn change(run: &[Point]) -> (f64, f64) {
    let (a, b) = (run[0], run[run.len() - 1]);
    let hours = (b.t - a.t) as f64 / 3600.0;
    let delta = if a.chg { f64::from(b.pct) - f64::from(a.pct) } else { f64::from(a.pct) - f64::from(b.pct) };
    (delta, hours)
}

pub fn estimate(points: &[Point]) -> Option<Estimate> {
    let all = runs(points);
    let last_run = *all.last()?;
    let now = *last_run.last()?;
    if now.chg {
        if now.pct >= 100 {
            return None;
        }
        // 和放电一样：当前这段够长就按它的速度，否则用过去够长的充电段的平均速度
        let long_enough = |(rise, hours): &(f64, f64)| *rise >= 3.0 && *hours >= 1.0 / 6.0;
        let (rate, current) = match change(last_run) {
            c if long_enough(&c) => (c.0 / c.1, true),
            _ => {
                let (r, h) = all
                    .iter()
                    .filter(|r| r[0].chg)
                    .map(|r| change(r))
                    .filter(long_enough)
                    .fold((0.0, 0.0), |(sr, sh), (r, h)| (sr + r, sh + h));
                if h == 0.0 {
                    return None;
                }
                (r / h, false)
            }
        };
        if rate <= 0.0 {
            return None;
        }
        let minutes = (f64::from(100 - now.pct) / rate * 60.0).round() as u32;
        return Some(Estimate { minutes, charging: true, current });
    }
    // 当前这段放电够长：按它的速度算
    let (drop, hours) = change(last_run);
    let (rate, current) = if drop >= 5.0 && hours >= 1.0 {
        (drop / hours, true)
    } else {
        // 否则用过去所有够长的放电段的平均速度
        let (d, h) = all
            .iter()
            .filter(|r| !r[0].chg)
            .map(|r| change(r))
            .filter(|(d, h)| *d >= 5.0 && *h >= 1.0)
            .fold((0.0, 0.0), |(sd, sh), (d, h)| (sd + d, sh + h));
        if h == 0.0 {
            return None;
        }
        (d / h, false)
    };
    if rate <= 0.0 {
        return None;
    }
    let minutes = (f64::from(now.pct) / rate * 60.0).round() as u32;
    Some(Estimate { minutes, charging: false, current })
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: u64 = 3600;

    fn p(t: u64, pct: u8, chg: bool) -> Point {
        Point { t, pct, chg, start: false }
    }

    #[test]
    fn records_changes_and_at_most_every_ten_minutes() {
        let mut h = History::in_memory();
        h.push("k", p(1000, 80, false));
        h.push("k", p(1300, 80, false)); // 5 分钟、没变化：不记
        h.push("k", p(1700, 80, false)); // 11 分钟：记
        h.push("k", p(1800, 79, false)); // 变化：记
        h.push("k", p(1800, 78, false)); // 同一时刻：不记
        let pts = h.points("k", 0);
        assert_eq!(pts.iter().map(|p| (p.t, p.pct)).collect::<Vec<_>>(), vec![(1000, 80), (1700, 80), (1800, 79)]);
        assert!(pts[0].start && !pts[1].start);
    }

    #[test]
    fn gap_starts_a_new_segment() {
        let mut h = History::in_memory();
        h.push("k", p(0, 80, false));
        h.push("k", p(GAP_SECS + 1, 70, false));
        assert!(h.points("k", 0)[1].start);
    }

    #[test]
    fn estimate_from_current_discharge() {
        // 2 小时降了 10%：每小时 5%，剩 60% → 12 小时
        let pts = [p(0, 70, false), p(H, 65, false), p(2 * H, 60, false)];
        assert_eq!(estimate(&pts), Some(Estimate { minutes: 720, charging: false, current: true }));
    }

    #[test]
    fn estimate_falls_back_to_past_average() {
        // 过去一段：4 小时降 20%（每小时 5%）；当前这段刚开始，只降了 1%
        let mut pts = vec![p(0, 90, false), p(4 * H, 70, false)];
        let mut q = p(5 * H, 100, true);
        q.start = true;
        pts.push(q);
        pts.push(p(6 * H, 50, false));
        pts.push(p(6 * H + 600, 49, false));
        let e = estimate(&pts).unwrap();
        assert!(!e.charging && !e.current);
        assert_eq!(e.minutes, (49.0 / 5.0 * 60.0_f64).round() as u32);
    }

    #[test]
    fn not_enough_data_gives_no_estimate() {
        assert_eq!(estimate(&[p(0, 80, false), p(H / 2, 78, false)]), None);
        assert_eq!(estimate(&[]), None);
    }

    #[test]
    fn estimate_time_to_full() {
        // 30 分钟升了 20%：每小时 40%，从 60% 到 100% 要 60 分钟
        let pts = [p(0, 40, true), p(H / 2, 60, true)];
        assert_eq!(estimate(&pts), Some(Estimate { minutes: 60, charging: true, current: true }));
    }

    #[test]
    fn time_to_full_falls_back_to_past_charges() {
        // 过去一次：30 分钟从 40% 充到 60%（每小时 40%）；现在刚插上电，只有一个点
        let mut now = p(3 * H, 50, true);
        now.start = true;
        let pts = [p(0, 40, true), p(H / 2, 60, true), p(H, 59, false), now];
        let e = estimate(&pts).unwrap();
        assert!(e.charging && !e.current);
        assert_eq!(e.minutes, 75); // 还差 50%，每小时 40% → 75 分钟
    }

    #[test]
    fn saves_and_loads() {
        let dir = std::env::temp_dir().join(format!("periph-history-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("history.json");
        let mut h = History::load(&path);
        h.push("k", p(crate::model::now(), 50, false));
        h.save();
        let again = History::load(&path);
        assert_eq!(again.points("k", 0).len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
