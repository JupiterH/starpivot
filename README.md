<p align="center">
  <img src="design/icon/icon-dawn.png" width="128" alt="星枢 Starpivot 图标" />
</p>

<h1 align="center">星枢 Starpivot</h1>

<p align="center">统一管理无线鼠标、键盘和手柄：查看电量，调整 DPI 与灯光，自定义界面外观。<br/>
A themeable control center for wireless mice, keyboards and gamepads.</p>

<p align="center"><a href="https://github.com/JupiterH/starpivot/releases/latest"><b>下载最新版本</b></a> · Windows 10/11（x64） · macOS（Apple 芯片）</p>

---

## 下载与安装

请前往 [Releases](https://github.com/JupiterH/starpivot/releases) 下载安装包：

- **Windows**：推荐使用 `Starpivot_x.y.z_x64_en-US.msi`，也可使用 `Starpivot_x.y.z_x64-setup.exe`。安装包未进行代码签名，首次运行时 SmartScreen 可能提示“未知发布者”，请选择“更多信息 → 仍要运行”。
- **macOS（Apple 芯片）**：下载 `Starpivot_x.y.z_macos-arm64.zip`，解压后将 Starpivot 拖入“应用程序”文件夹。应用仅进行了临时（ad-hoc）签名，未经公证。首次打开时请右键点击并选择“打开”，或在“系统设置 → 隐私与安全性”中选择“仍要打开”。读取键盘类设备时，系统可能请求“输入监控”权限。

发布版本中的设备图为按设备类型绘制的线稿（厂商产品图不随程序分发），可在各设备的“自定义”页面中替换为自定义图片。

v0.1.0-beta.1 和 v0.1.0-beta.2 不含检查更新功能，需要手动安装一次新版本；之后的版本可在应用内更新。

## 功能

- **电量总览**：macOS 菜单栏直接显示各设备电量。Windows 通知区每台设备一个电量图标，充电、低电量、离线和有线各有样式，可在托盘菜单“托盘上显示的设备”中选择显示哪几台；鼠标停在图标上会弹出托盘卡片，显示电量、预计剩余时间（充电时为充满时间）、连接方式，以及过去 12 小时的电量曲线和未来 12 小时的预测。每 5 分钟自动刷新，设备插拔后立即刷新。
- **电量历史与续航估算**：保存最近 7 天的电量记录，在概览中绘制最近 24 小时的电量曲线和未来 12 小时的预测，并估算剩余使用时间（充电时估算充满所需时间）。数据不足时不进行估算。
- **读数时效**：休眠或关机的设备以灰色显示，并标注最后一次读取的时间；由电压换算得到的电量会在概览中注明“按电压估算”。
- **低电量提醒**：通过系统通知提醒，阈值可选 10%、15%、20%、30% 或关闭；每台设备在每次放电过程中只提醒一次。
- **3D 设备展示**：设备页以 3D 方式展示设备，支持拖动旋转、滚轮缩放和自动旋转（可关闭）；主页卡片中的设备小图同样由 3D 模型渲染生成。灯光设置中的颜色及呼吸、彩虹效果会实时映射到模型的发光部位。内置模型由程序生成，包括鼠标、87 键（TKL）键盘、双握把手柄和耳机；具有键位数据的键盘（如 Keydous NJ98）按实际配列生成。也可以在各设备的“自定义”页面中导入 `.glb` 模型。设备不支持 WebGL 时自动改用图片展示。可在“设置 → 设备展示”中切换 3D 与图片。
- **自定义设备图片**：可在各设备的“自定义”页面中替换设备图片；图片无法读取时自动改用线稿。
- **申请支持新设备**：可一键复制未识别设备的信息（厂商 ID、产品 ID、产品名称、用途页，不含序列号和设备路径），粘贴到 Issue 中提交。
- **罗技设备**（HID++ 2.0，支持 Unifying / Bolt / LIGHTSPEED 接收器、蓝牙、USB 以及 G 系列耳机）：电量、DPI、回报率和灯光（常亮、呼吸、彩虹循环）。鼠标处于板载配置模式（使用 G HUB 保存在鼠标中的配置）时，回报率由板载配置决定，星枢仅显示该值，不提供修改，也不会切换模式。设备休眠时保留上次读数并以灰色显示。
- **其他品牌**：索尼 DualSense / DUALSHOCK 4 手柄电量；Keydous NJ98 键盘（有线或 2.4G 接收器连接均可识别型号、读取电量，支持调整回报率和整体灯效，设置会保存到键盘中；两种连接显示为同一台设备）；系统可读取电量的蓝牙设备（macOS 读取系统记录，Windows 读取蓝牙 LE 标准电池服务，例如 Xbox 无线控制器）；以及以 JSON 数据描述的设备（内置 13 份数据、88 个型号，支持用户自行添加），详见 [docs/DEVICES.md](docs/DEVICES.md)。不带电池的 USB 有线鼠标、键盘、耳机和手柄也会列出，显示为有线连接，不读取电量。
- **主页与设备页**：主页以卡片形式列出所有设备，每张卡片显示设备图片、名称、电量及状态（预计剩余时间、充电中、离线时长或有线连接），并根据窗口大小自动排列为网格。点击卡片进入设备页，可通过左右箭头切换设备；点击模型或“设置 ›”后，模型移至左侧，右侧展开详情卡片，可在其中调整灯光、DPI 和按键，并在“自定义”页面中修改名称、图片和 3D 模型。
- **菜单栏与托盘**：macOS 上标题栏与界面融为一体，菜单栏使用单色图标；Windows 使用自绘标题栏，悬停托盘图标即可查看电量。
- **外观**：右上角齿轮进入设置页，界面可选浅色、深色或跟随系统，强调色可自选或跟随 Windows 强调色。高级选项中还可以切换主题包，主题包仅由 JSON、CSS 和图片组成，不能包含脚本，详见 [docs/THEMES.md](docs/THEMES.md)。
- **检查更新**：启动后和每天检查一次 GitHub Releases，发现新版本时在设置页、齿轮图标和托盘菜单中提示。在“设置 → 软件更新”中点击“更新并重启”后，程序会下载安装包、校验签名并安装；签名不符时不会安装。默认只提示正式版，勾选“接收预发布版本”后也会提示预发布版本。检查时只向 GitHub 请求公开的版本列表，不发送任何用户或设备信息；后台检查失败时不提示，一小时后重试。
- **单键灯光编辑器**：根据键位数据绘制键盘，可通过点击或拖动为单个按键设置颜色。Keydous NJ98 支持直接读写键盘中保存的 5 套自定义灯色（有线和 2.4G 连接均可）；每套灯色首次修改前会自动备份原有颜色，可在“槽位和方案 → 恢复备份”中确认恢复当前编辑的槽位。修改内容先在 3D 模型上预览，保存后才写入键盘并读回校验。5 套灯色均可重命名，也可将整套颜色写入任意一套，或保存为星枢本地的灯光方案以便随时套用。
- **灯光方案导入与导出**：可将全部灯光方案导出为一个 JSON 文件（保存到系统的“下载”文件夹），在其他电脑上导入或分享给他人。导入时会检查整个文件，存在错误时不导入任何内容；导入仅新增方案，不会覆盖或删除已有方案。
- **所有设备统一灯光**：在任意一台设备的“灯光”页面中开启后，其他可调节灯光的设备会使用相同的灯效和颜色，此后修改其中一台即同步到其余设备；离线设备在重新连接后同步。每台设备均可选择“这台单独设置”。自定义按键灯色仅用于对应的键盘，不参与统一。
- **Windows 动态光效提示**：检测到 Windows 11 的“动态光效”正在控制某台设备的灯光时，在该设备“灯光”页面的顶部给出提示，并可直接打开相应的 Windows 设置页面。星枢不会修改系统设置。

## 支持情况

项目处于早期开发阶段，功能和接口可能会调整。

| 设备 | 支持情况 |
|---|---|
| 罗技 HID++ 2.0 鼠标（如 G Pro Wireless、M650） | 电量、DPI、回报率、灯光（实验性） |
| 罗技 G 系列耳机、0xC54F 直通接收器 | 电量（实验性，参考 Solaar / HeadsetControl 的公开资料实现） |
| 索尼 DualSense / DUALSHOCK 4 | 电量（实验性，只读取设备上报的数据，不向设备发送指令） |
| JSON 数据描述的设备（容源、Lofree、雷蛇黑鲨 V3 Pro 等 88 个型号） | 电量（数据来自 myfinder-device-battery，验证等级见各设备数据） |
| macOS 系统蓝牙电量 | 电量（实验性） |
| Windows 蓝牙 LE 电池服务 | 电量（仅限已连接的设备；已在 Windows 11 上使用 Xbox 无线控制器验证） |
| Xbox 无线控制器、Switch Pro 手柄 | Xbox 控制器通过蓝牙连接时显示电量；暂不支持震动和 Switch Pro 手柄 |
| Keydous NJ98 | 有线和 2.4G 接收器连接：识别型号、电量和充电状态、回报率和整体灯效（关闭 / 常亮 / 呼吸 / 循环），自定义按键灯色（5 套，单键改色、亮度），设置会保存到键盘中；两种连接显示为同一台设备。按键映射为演示功能 |
| 按键映射 | 演示功能 |

星枢可与 G HUB、Logi Options+ 同时读取电量（每个请求使用独立的软件 ID，不会与这些软件的回包混淆）。如果无法读取，请退出这些软件后再刷新。调整 DPI 或灯光前建议先退出这些软件，以免设置被覆盖。

## 目录

- `crates/hidpp`：罗技 HID++ 协议库（`cargo test -p hidpp`）
- `crates/periph`：多品牌设备层：设备模型、驱动链、JSON 设备数据（`cargo test -p periph`），见 [docs/DEVICES.md](docs/DEVICES.md)
- `crates/periph-cli`：命令行工具，用于在设备上调试协议
- `app/`：Tauri 桌面程序（`app/ui` 前端，`app/src-tauri` 后端）
- `docs/THEMES.md`：主题接口；`examples/themes/`：示例主题
- `design/icon/`：图标及生成脚本（`python3 make_icon.py`；仅重新生成菜单栏图标时使用 `python3 make_icon.py tray`）
- `.github/workflows/`：`ci.yml` 在每次推送和 PR 时检查格式、Clippy 和测试；`package.yml` 生成安装包，推送 `v*` 标签时自动发布到 Releases

## 编译

需要 Rust（rustup）和 Node.js。Windows 上请使用 MSVC 工具链。

```bash
cd app
npm install
npx tauri build            # Windows 生成 msi / nsis 安装包
npx tauri build --bundles app   # macOS 仅生成 .app（自动进行 ad-hoc 签名）
```

生成的文件位于 `target/release/bundle/`。

### 发布新版本

1. 修改 `app/src-tauri/tauri.conf.json` 和 `app/package.json` 中的版本号，两处须一致，并且每次发布都要递增。正式版使用 `x.y.z`；预发布版使用 `x.y.z-N`，其中 `N` 是从 1 开始的数字。Windows 的 MSI 不接受带字母的版本号，因此不能使用 `0.2.0-beta.1` 这类写法。新旧顺序为 `0.2.0-1` < `0.2.0-2` < `0.2.0`。
2. 提交后推送标签，标签为 `v` 加版本号（如 `git tag v0.2.0-1 && git push origin v0.2.0-1`）。GitHub Actions 会检查版本号，构建并签名 Windows 和 macOS 安装包，生成更新清单 `latest.json`，然后创建 Release。标签中包含 `-` 时标记为预发布版本。

已安装的星枢只接受使用同一私钥签名的更新，因此发布前需要设置一次更新签名密钥：

1. 在 `app` 目录运行 `npx tauri signer generate -w <仓库以外的路径>/starpivot-updater.key`，并设置密码。
2. 在仓库 Secrets 中添加 `TAURI_SIGNING_PRIVATE_KEY`（私钥文件的内容）和 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`（密码）。
3. 将 `.key.pub` 文件的内容填入 `app/src-tauri/tauri.conf.json` 的 `plugins.updater.pubkey`。公钥可以公开。

请妥善备份私钥和密码，不要提交到仓库。私钥或密码丢失后，已安装的版本将无法再在应用内更新，只能手动安装。未填写公钥时，程序仍会检查更新，但只提供下载页面的链接。

调试更新功能：调试版可通过环境变量 `STARPIVOT_UPDATE_API` 将检查地址改为本机的模拟接口，正式版不读取该变量。

界面调试：在 `app` 目录运行 `npm run preview`，然后在浏览器中打开 `http://localhost:8778/`，页面会显示演示设备。

设备图：厂商产品图不随仓库分发。程序按以下顺序选用第一个可用的图片：
1. 在设备的“自定义”页面中选择的图片（PNG / JPEG / GIF / WebP，最大 8 MB），按设备保存在数据目录的 `device-images/` 中，可随时恢复默认图片；
2. 主题中按型号指定的图片（见 [docs/THEMES.md](docs/THEMES.md)）；
3. 编译前放入 `app/ui/assets/devices/` 的图片（文件名见 `app/ui/js/images.js`）；
4. 按设备类型绘制的线稿。图片无法读取时也会改用线稿。

3D 模型：内置模型由程序生成，不包含任何厂商模型。可在设备的“自定义”页面中导入 3D 模型，仅支持 glTF 2.0 二进制格式（.glb），最大 50 MB。模型按设备保存在数据目录的 `device-models/` 中，仅在本机使用，不会上传或随程序分发。

## 命令行

```bash
cargo run -p periph-cli -- list
cargo run -p periph-cli -- families          # 列出内置和自定义的设备数据
cargo run -p periph-cli -- dpi 1600 --name pro
cargo run -p periph-cli -- rate 500 --name nj98
cargo run -p periph-cli -- custom 1 2 --name nj98        # 自定义灯色第 1 套、亮度 2
cargo run -p periph-cli -- keys --name nj98              # 列出这一套里有颜色的键
cargo run -p periph-cli -- paint 1 41 ff0000 --name nj98 # 第 1 套的 Esc（键码 41）改成红色
cargo run -p periph-cli -- led static ff0000
cargo run -p periph-cli -- led breathe 00ff00 4000
cargo run -p periph-cli -- led cycle
cargo run -p periph-cli -- led off
```

## 许可证

[AGPL-3.0-or-later](LICENSE)。您可以自由使用、修改和再发布本项目；再发布修改版本时，须同样以 AGPL-3.0 开源并提供源代码；将修改版本作为网络服务提供给他人使用时，也须向使用者提供源代码。

- 罗技 HID++ 部分参考了 [Solaar](https://github.com/pwr-Solaar/Solaar)（GPL-2.0-or-later）和 [libratbag](https://github.com/libratbag/libratbag)（MIT）的公开资料，代码为自行编写。
- 多品牌架构参考了 [myfinder-device-battery](https://github.com/wushuai0802/myfinder-device-battery)（AGPL-3.0）和 [BatteryHub](https://github.com/ferloom/Wireless-Device-Battery-Monitor)（GPL-3.0）的做法，代码为自行编写；`crates/periph/devices/` 里的设备数据取自 myfinder-device-battery，来源见该目录的 README。
- 3D 渲染使用 [three.js](https://threejs.org/)（MIT），未经修改地存放在 `app/ui/vendor/three/`，说明见该目录的 README。
- 手柄报告格式参考 Linux 内核 `drivers/hid/hid-playstation.c`（GPL-2.0）的公开资料，代码为自行编写。
- 主题包属于数据而非程序，作者可为自己的主题选择任意许可证（建议 CC-BY-4.0），并在 `theme.json` 的 `license` 字段中注明。
- 厂商产品图的版权归各厂商所有，不随本仓库分发。
