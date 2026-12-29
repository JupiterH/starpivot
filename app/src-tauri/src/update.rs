//! 检查更新和应用内更新。
//!
//! 启动后和每天查一次 GitHub Releases，挑出比当前版本新的最新一版，在设置页和托盘菜单提示；
//! 用户点「更新」后由 tauri-plugin-updater 下载那一版的 latest.json 和安装包，校验签名再安装。
//!
//! 请求里不带任何用户或设备信息：地址是固定的，User-Agent 是通用名字。
//! 后台检查失败（断网、限流、返回内容异常）时什么也不提示，过一小时再试；只有用户自己点「检查更新」才显示原因。

use std::sync::Mutex;
use std::time::Duration;

use semver::Version;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::UpdaterExt;

const RELEASES_API: &str = "https://api.github.com/repos/JupiterH/starpivot/releases?per_page=30";
const RELEASE_PAGE: &str = "https://github.com/JupiterH/starpivot/releases/tag/";
/// 打包时和安装包一起上传的更新清单（版本、下载地址、签名），见 app/scripts/release.js。
const MANIFEST: &str = "latest.json";
const USER_AGENT: &str = "app-update-check";

/// 启动后等一会儿再查，不和读设备抢时间；开机自启时网络也多半还没通。
const FIRST_CHECK_AFTER: Duration = Duration::from_secs(10);
const CHECK_EVERY: u64 = 24 * 3600;
/// 多久看一次该不该查。按系统时间算，电脑睡眠过也不会漏；查失败时也按这个间隔重试。
const TICK: Duration = Duration::from_secs(3600);
const TIMEOUT: Duration = Duration::from_secs(20);

// ---------- 挑版本 ----------

/// GitHub Releases 接口返回的一条，只取用得到的字段。
#[derive(Debug, Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

/// 找到的新版本。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Found {
    #[serde(serialize_with = "as_text")]
    version: Version,
    prerelease: bool,
    /// 发布页地址
    #[serde(skip)]
    page: String,
    /// 更新清单的地址；这一版没有上传清单时为空，只能去发布页手动下载。
    #[serde(skip)]
    manifest: Option<String>,
}

fn as_text<S: serde::Serializer>(v: &Version, s: S) -> Result<S::Ok, S::Error> {
    s.collect_str(v)
}

/// 标签 → 版本号：去掉开头的 v，其余要符合语义化版本。不认识的标签返回空。
fn tag_version(tag: &str) -> Option<Version> {
    Version::parse(tag.strip_prefix('v')?).ok()
}

/// 比当前版本新的最新一版。标签带「-」的和 GitHub 上标成预发布的都算预发布，只在用户选了接收时才考虑。
///
/// 按语义化版本比较：0.2.0-1 < 0.2.0-2 < 0.2.0-10 < 0.2.0。早期的 v0.1.0-beta.1 / beta.2 程序版本号都是
/// 0.1.0，标签比 0.1.0 小，不会被当成新版本。
fn newest(releases: Vec<Release>, current: &Version, with_prerelease: bool) -> Option<Found> {
    releases
        .into_iter()
        .filter(|r| !r.draft)
        .filter_map(|r| {
            let version = tag_version(&r.tag_name)?;
            Some(Found {
                prerelease: r.prerelease || !version.pre.is_empty(),
                page: format!("{RELEASE_PAGE}{}", r.tag_name),
                manifest: r.assets.into_iter().find(|a| a.name == MANIFEST).map(|a| a.browser_download_url),
                version,
            })
        })
        .filter(|f| with_prerelease || !f.prerelease)
        .filter(|f| f.version.cmp_precedence(current).is_gt())
        .max_by(|a, b| a.version.cmp_precedence(&b.version))
}

// ---------- 状态 ----------

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Phase {
    #[default]
    Idle,
    Checking,
    Downloading,
    /// 下载完、签名也对，正在启动安装程序（Windows 上程序随后退出，由安装程序重新打开）
    Installing,
}

/// 发给界面的更新状态。
#[derive(Debug, Clone, Default, Serialize)]
pub struct Status {
    current: String,
    phase: Phase,
    found: Option<Found>,
    /// 能不能在应用里直接更新；不能时只给发布页链接。
    installable: bool,
    /// 上次查成功的时间（Unix 秒）
    checked_at: Option<u64>,
    /// 下载进度（百分比），不知道总大小时为空
    percent: Option<u8>,
    /// 用户自己点的检查或更新失败的原因；后台检查失败不写在这里。
    error: Option<String>,
}

#[derive(Default)]
pub struct Updates {
    /// 只短时间持有，拿着它时不调用任何 Tauri 接口。
    status: Mutex<Status>,
    /// 检查和安装一次只做一件，后来的排队。
    gate: tauri::async_runtime::Mutex<()>,
}

fn status(app: &AppHandle) -> Status {
    app.state::<Updates>().status.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// 改状态并告诉界面；「有没有新版本」变了时重建托盘菜单。
fn change(app: &AppHandle, f: impl FnOnce(&mut Status)) {
    let has_key = has_key(app);
    let (now, found_changed) = {
        let updates = app.state::<Updates>();
        let mut s = updates.status.lock().unwrap_or_else(|e| e.into_inner());
        let before = s.found.clone();
        f(&mut s);
        s.installable = has_key && s.found.as_ref().is_some_and(|f| f.manifest.is_some());
        (s.clone(), before != s.found)
    };
    let _ = app.emit("update", &now);
    if found_changed {
        crate::rebuild_tray_menu_soon(app);
    }
}

/// 新版本号，托盘菜单用。
pub fn available(app: &AppHandle) -> Option<String> {
    status(app).found.map(|f| f.version.to_string())
}

/// 编译时有没有配置更新签名公钥（tauri.conf.json 的 plugins.updater.pubkey）。没有就没法校验安装包，不提供应用内更新。
fn has_key(app: &AppHandle) -> bool {
    app.config()
        .plugins
        .0
        .get("updater")
        .and_then(|u| u.get("pubkey"))
        .and_then(|k| k.as_str())
        .is_some_and(|k| !k.trim().is_empty())
}

// ---------- 检查 ----------

/// 调试版可以用环境变量 STARPIVOT_UPDATE_API 换成本机的模拟接口；正式版固定用 GitHub。
fn releases_api() -> String {
    #[cfg(debug_assertions)]
    if let Ok(url) = std::env::var("STARPIVOT_UPDATE_API") {
        return url;
    }
    RELEASES_API.to_string()
}

async fn fetch(url: &str) -> Result<Vec<Release>, String> {
    let client = reqwest::Client::builder().user_agent(USER_AGENT).timeout(TIMEOUT).build().map_err(|e| e.to_string())?;
    let res = client
        .get(url)
        .header("accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| if e.is_timeout() { "连接 GitHub 超时".to_string() } else { "连不上 GitHub".to_string() })?;
    match res.status().as_u16() {
        200..=299 => res.json().await.map_err(|_| "GitHub 返回的内容看不懂".to_string()),
        403 | 429 => Err("GitHub 限制了请求次数，过一会儿再试".into()),
        code => Err(format!("GitHub 返回错误 {code}")),
    }
}

/// 查一次。`manual`：用户自己点的，失败时把原因显示出来；后台的失败只写日志，保留上次的结果。
async fn check(app: &AppHandle, manual: bool) {
    let updates = app.state::<Updates>();
    let _one = updates.gate.lock().await;
    change(app, |s| {
        s.phase = Phase::Checking;
        if manual {
            s.error = None;
        }
    });
    let result = fetch(&releases_api()).await;
    // 查完再读设置：查的时候用户可能刚改了「接收预发布版本」
    let with_prerelease = crate::load_settings(app).prerelease_updates;
    let current = app.package_info().version.clone();
    change(app, |s| {
        s.phase = Phase::Idle;
        match result {
            Ok(list) => {
                s.found = newest(list, &current, with_prerelease);
                s.checked_at = Some(periph::model::now());
                s.error = None;
            }
            Err(e) => {
                eprintln!("检查更新失败：{e}");
                if manual {
                    s.error = Some(format!("检查失败：{e}"));
                }
            }
        }
    });
}

/// 该不该查：没查成功过，或距上次成功满一天（系统时间被往回调过也算）。
fn due(checked_at: Option<u64>, now: u64) -> bool {
    checked_at.is_none_or(|t| now < t || now - t >= CHECK_EVERY)
}

/// 启动时调用：登记状态，开始后台检查。
pub fn start(app: &AppHandle) {
    let status = Status { current: app.package_info().version.to_string(), ..Status::default() };
    app.manage(Updates { status: Mutex::new(status), ..Updates::default() });
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK_AFTER).await;
        loop {
            if due(status_checked_at(&app), periph::model::now()) {
                check(&app, false).await;
            }
            tokio::time::sleep(TICK).await;
        }
    });
}

fn status_checked_at(app: &AppHandle) -> Option<u64> {
    status(app).checked_at
}

// ---------- 安装 ----------

/// 下载、校验、安装找到的新版本。Windows 上成功后程序直接退出，由安装程序重新打开；macOS 上自己重启。
async fn install(app: &AppHandle) -> Result<(), String> {
    let updates = app.state::<Updates>();
    let _one = updates.gate.lock().await;
    let now = status(app);
    let found = now.found.filter(|_| now.installable).ok_or("没有可以直接安装的新版本")?;
    let manifest = found.manifest.as_deref().unwrap_or_default().parse().map_err(|_| "更新清单的地址不对")?;
    change(app, |s| {
        s.phase = Phase::Downloading;
        s.percent = None;
        s.error = None;
    });

    let failed = |e: tauri_plugin_updater::Error| {
        eprintln!("更新失败：{e}");
        explain(&e)
    };
    let update = app
        .updater_builder()
        .endpoints(vec![manifest])
        .map_err(failed)?
        // 下载大小不定，不限总时间，只限连接和两次收到数据之间的间隔，断网时不会一直停在「正在下载」
        .configure_client(|c| c.connect_timeout(TIMEOUT).read_timeout(TIMEOUT))
        .build()
        .map_err(failed)?
        .check()
        .await
        .map_err(failed)?
        .filter(|u| u.version == found.version.to_string())
        .ok_or("更新清单里的版本和发布页对不上")?;

    let mut got = 0u64;
    let bytes = update
        .download(
            |chunk, total| {
                got += chunk as u64;
                let percent = total.filter(|t| *t > 0).map(|t| (got * 100 / t).min(100) as u8);
                if percent != status(app).percent {
                    change(app, |s| s.percent = percent);
                }
            },
            || {},
        )
        .await
        .map_err(failed)?;
    change(app, |s| s.phase = Phase::Installing);

    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // 等正在进行的设备读写做完再退出，免得键盘灯色只写了一半
        handle.state::<crate::HubState>().with(|_| ());
        update.install(bytes)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| {
        // Windows 上启动安装程序前窗口已经藏起来了，没启动成要把窗口叫回来
        crate::show_window(app);
        failed(e)
    })?;
    app.restart()
}

/// 更新插件的错误换成用户看得懂的话。
fn explain(e: &tauri_plugin_updater::Error) -> String {
    use tauri_plugin_updater::Error as E;
    match e {
        E::Minisign(_) | E::Base64(_) | E::SignatureUtf8(_) | E::SignedVersionMismatch { .. } | E::MissingSignedVersion => {
            "安装包签名不对，没有安装".into()
        }
        E::TargetNotFound(_) | E::TargetsNotFound(_) => "这一版没有适合这台电脑的安装包".into(),
        E::Reqwest(_) | E::Network(_) | E::ReleaseNotFound => "下载中断，检查网络后再试".into(),
        other => other.to_string(),
    }
}

// ---------- 给界面的命令 ----------

#[tauri::command]
pub fn update_status(app: AppHandle) -> Status {
    status(&app)
}

#[tauri::command]
pub async fn check_update(app: AppHandle) {
    check(&app, true).await;
}

#[tauri::command]
pub async fn install_update(app: AppHandle) {
    if let Err(e) = install(&app).await {
        change(&app, |s| {
            s.phase = Phase::Idle;
            s.percent = None;
            s.error = Some(format!("更新失败：{e}"));
        });
    }
}

/// 设置要不要接收预发布版本，改完马上按新的设置查一次。
#[tauri::command]
pub async fn set_prerelease_updates(app: AppHandle, on: bool) -> Result<(), String> {
    let mut s = crate::load_settings(&app);
    s.prerelease_updates = on;
    crate::save_settings(&app, &s)?;
    if !on {
        // 先收起预发布版的提示，不等检查结果（可能断网）
        change(&app, |s| s.found = s.found.take().filter(|f| !f.prerelease));
    }
    check(&app, true).await;
    Ok(())
}

/// 在浏览器里打开新版本的发布页。
#[tauri::command]
pub fn open_update_page(app: AppHandle) -> Result<(), String> {
    let found = status(&app).found.ok_or("没有新版本")?;
    crate::reveal(found.page.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    /// 只有标签的发布；标签带「-」时标成预发布，和 package.yml 一致。
    fn release(tag: &str) -> Release {
        let url = format!("https://example.test/{tag}/latest.json");
        Release {
            tag_name: tag.into(),
            draft: false,
            prerelease: tag.contains('-'),
            assets: vec![Asset { name: MANIFEST.into(), browser_download_url: url }],
        }
    }

    fn pick(tags: &[&str], current: &str, with_prerelease: bool) -> Option<String> {
        newest(tags.iter().map(|t| release(t)).collect(), &v(current), with_prerelease).map(|f| f.version.to_string())
    }

    #[test]
    fn the_early_betas_are_not_newer_than_the_program_version_they_shipped_with() {
        let tags = ["v0.1.0-beta.2", "v0.1.0-beta.1"];
        assert_eq!(pick(&tags, "0.1.0", true), None);
        assert_eq!(pick(&tags, "0.1.0", false), None);
    }

    #[test]
    fn picks_the_highest_version_no_matter_the_order_on_the_page() {
        assert_eq!(pick(&["v0.1.9", "v0.1.10", "v0.1.2"], "0.1.1", false).as_deref(), Some("0.1.10"));
        assert_eq!(pick(&["v0.1.9", "v0.1.10"], "0.1.10", false), None);
        assert_eq!(pick(&["v0.1.9"], "0.2.0", false), None);
    }

    #[test]
    fn prereleases_are_offered_only_to_those_who_asked() {
        let tags = ["v0.3.0-1", "v0.2.0"];
        assert_eq!(pick(&tags, "0.1.0", false).as_deref(), Some("0.2.0"));
        assert_eq!(pick(&tags, "0.1.0", true).as_deref(), Some("0.3.0-1"));
        assert_eq!(pick(&["v0.3.0-1"], "0.2.0", false), None);
    }

    #[test]
    fn a_release_marked_prerelease_on_github_counts_even_without_a_suffix() {
        let mut r = release("v0.3.0");
        r.prerelease = true;
        assert_eq!(newest(vec![r], &v("0.2.0"), false), None);
    }

    #[test]
    fn numeric_prereleases_compare_by_number_and_come_before_the_final_release() {
        assert_eq!(pick(&["v0.2.0-9", "v0.2.0-10"], "0.2.0-2", true).as_deref(), Some("0.2.0-10"));
        assert_eq!(pick(&["v0.2.0-10", "v0.2.0"], "0.2.0-10", true).as_deref(), Some("0.2.0"));
        // 装着预发布版的人关掉「接收预发布版本」，仍然能等到正式版
        assert_eq!(pick(&["v0.2.0-10", "v0.2.0"], "0.2.0-2", false).as_deref(), Some("0.2.0"));
        assert_eq!(pick(&["v0.2.0-10"], "0.2.0", true), None);
    }

    #[test]
    fn drafts_and_tags_that_are_not_versions_are_skipped() {
        let mut draft = release("v9.0.0");
        draft.draft = true;
        let list = vec![draft, release("nightly"), release("v1.2"), release("0.5.0"), release("v0.2.0")];
        assert_eq!(newest(list, &v("0.1.0"), true).map(|f| f.version), Some(v("0.2.0")));
    }

    #[test]
    fn a_release_without_a_manifest_is_still_announced_but_only_with_its_page() {
        let mut r = release("v0.2.0");
        r.assets.clear();
        let found = newest(vec![r], &v("0.1.0"), false).unwrap();
        assert_eq!(found.manifest, None);
        assert_eq!(found.page, "https://github.com/JupiterH/starpivot/releases/tag/v0.2.0");
    }

    #[test]
    fn checks_once_a_day_and_again_after_a_failure() {
        assert!(due(None, 1_000_000));
        assert!(!due(Some(1_000_000), 1_000_000 + CHECK_EVERY - 1));
        assert!(due(Some(1_000_000), 1_000_000 + CHECK_EVERY));
        assert!(due(Some(1_000_000), 999_999));
    }

    /// 起一个只答一次的本机接口，返回它的地址和收到的请求。
    fn serve(response: &'static str) -> (String, std::thread::JoinHandle<String>) {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/releases", server.local_addr().unwrap());
        let seen = std::thread::spawn(move || {
            let (mut conn, _) = server.accept().unwrap();
            let mut buf = vec![0; 8192];
            let n = conn.read(&mut buf).unwrap();
            conn.write_all(response.as_bytes()).unwrap();
            String::from_utf8_lossy(&buf[..n]).into_owned()
        });
        (url, seen)
    }

    fn fetch_now(url: &str) -> Result<Vec<Release>, String> {
        tauri::async_runtime::block_on(fetch(url))
    }

    #[test]
    fn the_request_carries_nothing_about_the_user_or_the_device() {
        let (url, seen) = serve("HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\n[]");
        assert!(fetch_now(&url).unwrap().is_empty());
        let request = seen.join().unwrap().to_lowercase();
        let mut headers: Vec<&str> = request.lines().skip(1).filter_map(|l| l.split_once(':')).map(|(k, _)| k).collect();
        headers.sort_unstable();
        assert!(request.starts_with("get /releases http/1.1\r\n"), "{request}");
        assert_eq!(headers, ["accept", "host", "user-agent"]);
        assert!(request.contains("user-agent: app-update-check\r\n"), "{request}");
    }

    #[test]
    fn rate_limits_server_errors_and_odd_content_are_errors_not_crashes() {
        for (response, reason) in [
            ("HTTP/1.1 403 Forbidden\r\ncontent-length: 0\r\nconnection: close\r\n\r\n", "限制了请求次数"),
            ("HTTP/1.1 429 Too Many Requests\r\ncontent-length: 0\r\nconnection: close\r\n\r\n", "限制了请求次数"),
            ("HTTP/1.1 502 Bad Gateway\r\ncontent-length: 0\r\nconnection: close\r\n\r\n", "502"),
            ("HTTP/1.1 200 OK\r\ncontent-length: 6\r\nconnection: close\r\n\r\n<html>", "看不懂"),
            ("HTTP/1.1 200 OK\r\ncontent-length: 14\r\nconnection: close\r\n\r\n{\"message\":\"\"}", "看不懂"),
        ] {
            let (url, seen) = serve(response);
            let e = fetch_now(&url).unwrap_err();
            assert!(e.contains(reason), "{response} → {e}");
            seen.join().unwrap();
        }
    }

    /// 要联网，平时不跑：cargo test -p starpivot -- --ignored
    #[test]
    #[ignore]
    fn the_real_github_answer_can_be_read() {
        let list = fetch_now(RELEASES_API).unwrap();
        assert!(list.iter().any(|r| r.tag_name == "v0.1.0-beta.2"));
    }

    #[test]
    fn no_network_is_an_error_not_a_crash() {
        // 绑定后马上放掉的端口：没有程序在听
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        assert!(fetch_now(&format!("http://127.0.0.1:{port}/")).is_err());
    }
}
