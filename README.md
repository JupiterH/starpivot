<p align="center">
  <img src="design/icon/icon-dawn.png" width="128" alt="星枢 Starpivot 图标" />
</p>

<h1 align="center">星枢 Starpivot</h1>

<p align="center">把鼠标、键盘、手柄收在一处：看电量、调 DPI、调灯光、换外观。<br/>
A small, themeable control center for your wireless mice, keyboards and gamepads.</p>

<p align="center"><a href="https://github.com/JupiterH/starpivot/releases/latest"><b>下载最新版</b></a> · Windows 10/11（x64） · macOS（Apple 芯片）</p>

---

## 下载和安装

到 [Releases](https://github.com/JupiterH/starpivot/releases) 下载：

- **Windows**：`Starpivot_x.y.z_x64_en-US.msi`（推荐）或 `Starpivot_x.y.z_x64-setup.exe`。安装包没有代码签名，第一次运行时 SmartScreen 可能提示「未知发布者」，点「更多信息 → 仍要运行」。
- **macOS（Apple 芯片）**：`Starpivot_x.y.z_macos-arm64.zip`，解压后把 Starpivot 拖进「应用程序」。只做了临时（ad-hoc）签名、没有公证：第一次打开请右键 →「打开」，或在「系统设置 → 隐私与安全性」里点「仍要打开」。读键盘类设备时系统可能请求「输入监控」权限。

发布版的设备图是按类型画的线稿（厂商产品图不随程序分发），可以在每台设备的「自定义」里换成自己的图片。

## 功能

- **电量一览**：Mac 菜单栏直接显示各设备电量，Windows 托盘悬停可看；每 5 分钟自动刷新，设备插拔后马上刷新。
- **电量历史和剩余时间**：记录最近 7 天的电量，概览里画出最近 24 小时的曲线和未来 12 小时的预测，并估算还能用多久（充电时估算多久充满）。数据不够时不硬猜。
- **读数新旧一目了然**：睡眠或关机的设备变灰并显示「读到于 x 分钟前」；按电压换算的电量直接显示数值，在概览里注明「按电压估算」。
- **低电量提醒**：系统通知，阈值 10% / 15% / 20% / 30% 可选或关闭，每台设备每次放电只提醒一次。
- **3D 设备**：主设备图可以显示成 3D，拖动旋转、滚轮缩放、空闲时慢慢自转（可关），灯光页调的颜色和呼吸、彩虹效果会实时映射到模型的发光部位。内置模型由代码生成：鼠标、87 键（TKL）键盘、两侧握把的曲面手柄、耳机；每台设备也可以在「自定义」里换成自己的 `.glb` 模型。没有 WebGL 时自动退回图片。在「外观 → 设备展示」切换 3D / 图片。
- **设备图片**：每台设备都可以在「自定义」里换成自己选的图片，读不了时自动退回线稿。
- **申请支持新设备**：一键复制没识别的设备信息（厂商 ID、产品 ID、产品名、用途页，不含序列号和路径），贴到 issue 里即可。
- **罗技设备**（HID++ 2.0，Unifying / Bolt / LIGHTSPEED 接收器、蓝牙、USB、G 系列耳机）：电量、DPI、回报率、灯光（常亮 / 呼吸 / 彩虹循环）。鼠标处在板载配置模式（G HUB 存进鼠标的配置生效）时，回报率由鼠标里的配置决定，星枢只显示、不提供修改，也不会替你切换模式。设备睡着时保留上次读数并显示为灰色。
- **更多品牌**：索尼 DualSense / DUALSHOCK 4 手柄电量；Keydous NJ98 键盘（有线连接时认出型号、读电量，调回报率和整体灯效；这两项会存进键盘）；系统能读到电量的蓝牙设备（macOS 读系统记录，Windows 读蓝牙 LE 标准电池服务，例如 Xbox 无线控制器）；以及用 JSON 数据描述的设备（内置 13 份、88 个型号，用户也可以自己加），见 [docs/DEVICES.md](docs/DEVICES.md)。没有电池的 USB 有线鼠标、键盘、耳机、手柄也会列出来（显示为有线，不读电量）。
- **主界面 + 详情页**：主界面（展台）中间展示一台设备，底部是转盘式的设备列表：当前设备居中放大，一次显示 5 台，多出来的在两边虚化，左右切换时整排滑动。点设备进入它的详情页，调灯光、DPI、按键，在「自定义」里改名、换图片和 3D 模型。
- **菜单栏 / 托盘**：macOS 上标题栏和界面连成一片，菜单栏是单色图标；Windows 用自绘标题栏，托盘悬停看电量。
- **主题可以自定义**：在主界面「🎨 外观」里切换主题；自己做的主题只用 JSON + CSS + 图片，不能带脚本。见 [docs/THEMES.md](docs/THEMES.md)。
- **单键改色编辑器**：按键位数据画出键盘，点击或拖动给单个键上色（目前在演示模式里，用 Keydous NJ98 的键位）。

## 当前状态

早期版本，个人自用为主。

| 设备 | 状态 |
|---|---|
| 罗技 HID++ 2.0 鼠标（如 G Pro Wireless、M650） | 协议已实现，编解码有单元测试；**还没在真机上完整验证** |
| 罗技 G 系列耳机、0xC54F 直通接收器 | 按 Solaar / HeadsetControl 的资料实现，**未实机验证** |
| 索尼 DualSense / DUALSHOCK 4 | 按 Linux 内核 hid-playstation 的报告格式实现（只听不发），**未实机验证** |
| JSON 数据描述的设备（容源、Lofree、雷蛇黑鲨 V3 Pro 等 88 个型号） | 数据来自 myfinder-device-battery，原项目标为 C 级（待实机验证） |
| macOS 系统蓝牙电量 | 已实现，没有实机验证 |
| Windows 蓝牙 LE 电池服务 | 已实现，Xbox 无线控制器（蓝牙）在 Windows 11 上实测读到电量；只读已连接的设备 |
| Xbox 无线控制器、Switch Pro 手柄 | Xbox 蓝牙连接时经系统电池服务显示电量；震动、Switch Pro 后端未实现 |
| Keydous NJ98 | 有线连接：认型号、电量，调回报率和整体灯效（关 / 常亮 / 呼吸 / 循环），2026-12-02 实机验证；写入会存进键盘。2.4G 接收器下只显示为「2.4G 键盘」、只读电量；单键改色和改键仍是演示 |
| 改键 | 只有界面（演示模式） |

两个参考项目都和 G HUB、Logi Options+ 同时读电量（每个请求带轮换的软件 ID，不会认错对方的回包），星枢也照此实现，但还没在真机上验证；读不到时先退出它们再刷新。改 DPI、灯光时最好先退出它们，否则可能被它们改回去。

## 目录

- `crates/hidpp`：罗技 HID++ 协议库（`cargo test -p hidpp`）
- `crates/periph`：多品牌设备层：设备模型、驱动链、JSON 设备数据（`cargo test -p periph`），见 [docs/DEVICES.md](docs/DEVICES.md)
- `crates/periph-cli`：命令行工具，用来在真机上验证协议
- `app/`：Tauri 桌面程序（`app/ui` 前端，`app/src-tauri` 后端）
- `docs/THEMES.md`：主题接口；`examples/themes/`：示例主题
- `design/icon/`：图标及生成脚本（`python3 make_icon.py`；只重画菜单栏图标用 `python3 make_icon.py tray`）
- `.github/workflows/`：`ci.yml` 每次推送和 PR 都检查格式、Clippy、测试；`package.yml` 打安装包，推送 `v*` 标签时自动发布到 Releases

## 编译

需要 Rust（rustup）和 Node.js。Windows 上 rustup 选 MSVC 工具链。

```bash
cd app
npm install
npx tauri build            # Windows 生成 msi / nsis 安装包
npx tauri build --bundles app   # macOS 只生成 .app（自动做 ad-hoc 签名）
```

产物在 `target/release/bundle/` 下。

发布新版：改 `app/src-tauri/tauri.conf.json` 和 `app/package.json` 里的版本号，提交后推送标签（如 `git tag v0.1.0 && git push origin v0.1.0`），GitHub Actions 会编好 Windows 和 macOS 的安装包并建一个 Release。

界面调试：在 `app` 目录运行 `npm run preview`，浏览器打开 `http://localhost:8778/`，会显示演示设备。

设备图：厂商产品图不随仓库分发。按顺序取第一个有的：
1. 在设备的「自定义」里点「给它换张图片」，选一张 PNG / JPEG / GIF / WebP（最大 8 MB），按设备保存在数据目录的 `device-images/`，随时可以「恢复默认图片」；
2. 主题里按型号指定的图（见 [docs/THEMES.md](docs/THEMES.md)）；
3. 编译前放进 `app/ui/assets/devices/` 的图（文件名见 `app/ui/js/images.js`）；
4. 按设备类型画的线稿。图片读不了时也会退回线稿。

3D 模型：内置模型用代码生成，不含任何厂商模型。可以在设备「自定义」里「选 3D 模型（.glb）」，只接受 glTF 2.0 二进制，最大 50 MB，按设备保存在数据目录的 `device-models/`，只在本机使用、不会上传或随程序分发。

## 命令行

```bash
cargo run -p periph-cli -- list
cargo run -p periph-cli -- families          # 列出内置和自定义的设备数据
cargo run -p periph-cli -- dpi 1600 --name pro
cargo run -p periph-cli -- rate 500 --name nj98
cargo run -p periph-cli -- led static ff0000
cargo run -p periph-cli -- led breathe 00ff00 4000
cargo run -p periph-cli -- led cycle
cargo run -p periph-cli -- led off
```

## 许可证

[AGPL-3.0-or-later](LICENSE)。你可以自由使用、修改和再发布；再发布修改版时必须同样以 AGPL-3.0 开源并附上源代码；如果把修改版作为网络服务提供给他人使用，也必须向使用者提供源代码。

- 罗技 HID++ 部分参考了 [Solaar](https://github.com/pwr-Solaar/Solaar)（GPL-2.0-or-later）和 [libratbag](https://github.com/libratbag/libratbag)（MIT）的公开资料，代码为自行编写。
- 多品牌架构参考了 [myfinder-device-battery](https://github.com/wushuai0802/myfinder-device-battery)（AGPL-3.0）和 [BatteryHub](https://github.com/ferloom/Wireless-Device-Battery-Monitor)（GPL-3.0）的做法，代码为自行编写；`crates/periph/devices/` 里的设备数据取自 myfinder-device-battery，来源见该目录的 README。
- 3D 渲染使用 [three.js](https://threejs.org/)（MIT），原样放在 `app/ui/vendor/three/`，说明见该目录的 README。
- 手柄报告格式参考 Linux 内核 `drivers/hid/hid-playstation.c`（GPL-2.0）的公开资料，代码为自行编写。
- 主题包是数据而非程序，作者可以为自己的主题选择任意许可证（建议 CC-BY-4.0），在 `theme.json` 的 `license` 字段注明。
- 厂商产品图版权归各厂商，不随本仓库分发。
