<p align="center">
  <img src="design/icon/icon-dawn.png" width="128" alt="星枢 Starpivot 图标" />
</p>

<h1 align="center">星枢 Starpivot</h1>

<p align="center">把鼠标、键盘、手柄收在一处：看电量、调 DPI、调灯光、换外观。<br/>
A small, themeable control center for your wireless mice, keyboards and gamepads.</p>

---

## 功能

- **电量一览**：Mac 菜单栏直接显示各设备电量，Windows 托盘悬停可看；每 5 分钟自动刷新。
- **罗技设备**（HID++ 2.0，接收器 / 蓝牙 / USB）：电量、DPI、回报率、灯光（常亮 / 呼吸 / 彩虹循环）。
- **外观 = 布局 × 主题**：三种布局（视觉小说、角色选择、演出歌单）任意搭配主题；第三方主题只用 JSON + CSS + 图片，不能带脚本。见 [docs/THEMES.md](docs/THEMES.md)。
- **单键改色编辑器**：按键位数据画出键盘，点击或拖动给单个键上色（目前在演示模式里，用 Keydous NJ98 的键位）。

## 当前状态

早期版本，个人自用为主。

| 设备 | 状态 |
|---|---|
| 罗技 HID++ 2.0 鼠标（如 G Pro Wireless、M650） | 协议已实现，编解码有单元测试；**还没在真机上完整验证** |
| Xbox 无线控制器、Switch Pro 手柄 | 只有界面（演示模式），后端未实现 |
| Keydous NJ98 | 只有界面（演示模式），协议待接入 |
| 改键 | 只有界面（演示模式） |

使用前请退出 G HUB 和 Logi Options+，它们会和本程序抢设备。

## 目录

- `crates/hidpp`：罗技 HID++ 协议库（`cargo test -p hidpp`）
- `crates/periph-cli`：命令行工具，用来在真机上验证协议
- `app/`：Tauri 桌面程序（`app/ui` 前端，`app/src-tauri` 后端）
- `docs/THEMES.md`：主题接口；`examples/themes/`：示例主题
- `design/icon/`：图标及生成脚本（`python3 make_icon.py`）

## 编译

需要 Rust（rustup）和 Node.js。Windows 上 rustup 选 MSVC 工具链。

```bash
cd app
npm install
npx tauri build            # Windows 生成 msi / nsis 安装包
npx tauri build --bundles app   # macOS 只生成 .app
```

产物在 `target/release/bundle/` 下。

界面调试：在 `app` 目录运行 `npm run preview`，浏览器打开 `http://localhost:8778/`，会显示演示设备。

设备图：厂商产品图不随仓库分发。可以自己放到 `app/ui/assets/devices/`（文件名见 `app/ui/js/images.js`），没有图时显示线稿。

## 命令行

```bash
cargo run -p periph-cli -- list
cargo run -p periph-cli -- dpi 1600 --name pro
cargo run -p periph-cli -- led static ff0000
cargo run -p periph-cli -- led breathe 00ff00 4000
cargo run -p periph-cli -- led cycle
cargo run -p periph-cli -- led off
```

## 许可证

[AGPL-3.0-or-later](LICENSE)。你可以自由使用、修改和再发布；再发布修改版时必须同样以 AGPL-3.0 开源并附上源代码；如果把修改版作为网络服务提供给他人使用，也必须向使用者提供源代码。

- 罗技 HID++ 部分参考了 [Solaar](https://github.com/pwr-Solaar/Solaar)（GPL-2.0-or-later）和 [libratbag](https://github.com/libratbag/libratbag)（MIT）的公开资料，代码为自行编写。
- 主题包是数据而非程序，作者可以为自己的主题选择任意许可证（建议 CC-BY-4.0），在 `theme.json` 的 `license` 字段注明。
- 厂商产品图版权归各厂商，不随本仓库分发。
