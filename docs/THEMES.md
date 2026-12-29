# 主题接口 v1

> 状态：已实现（2026-12-02）。内置主题「素白」和示例主题 `examples/themes/night-show` 都按这份接口写。

## 目标

- 别人不改程序代码，只写 JSON + CSS + 图片，就能做出一套完整外观。
- 主题不能拿到设备控制权：本程序能改键、改灯、读设备，主题里**不允许 JS**。
- 程序升级后，旧主题尽量不坏：只承诺下面列出的「公开接口」，其余内部类名随时可能改。

## 界面结构和主题

- **布局**只有一种「展台」（id `select`），由程序内置，不提供切换。`body[data-layout]` 固定是 `select`，留着是为了已有主题能继续用。原来的「消息框」（`vn`）和「列表」（`setlist`）已在 2026-12 去掉。
- **界面**用 `body[data-view]` 区分：`home` 是主界面（中间展示一台设备，底部列出所有设备和电量），`device` 是设备详情页（左边展示设备，右边是设置面板，分区里有「自定义」），`settings` 是设置页（右上角齿轮进入）。
- **外观**是用户在「设置 → 外观」里选的：浅色 / 深色 / 跟随系统，加一个强调色（可以跟随 Windows 强调色）。外观盖在主题包上：主题包给出浅色、深色两套配色，用户选的强调色会覆盖主题包的 `accent`。
- **主题包**是高级选项，在「设置 → 主题包」里选择，选择会被记住。内置只有「素白」。

## 主题包结构

```
my-theme/
  theme.json      清单（必需）
  theme.css       样式（可选，文件名固定）
  assets/         图片、字体（可选，只能引用包内文件）
```

安装：「设置 → 主题包 → 打开主题文件夹」，把主题文件夹放进去，再点「重新载入」。

- macOS：`~/Library/Application Support/com.jupiterh.starpivot/themes/<文件夹>/`
- Windows：`%APPDATA%\com.jupiterh.starpivot\themes\<文件夹>\`

加载失败的主题会被跳过，原因显示在「设置 → 主题包」里。

## theme.json

```json
{
  "apiVersion": 1,
  "id": "night-show",
  "name": "夜间",
  "author": "someone",
  "version": "1.0.0",
  "license": "CC-BY-4.0",
  "description": "一句话介绍，显示在外观面板里",
  "tokens": {
    "paper": "#1d1b24",
    "ink": "#f1ece4",
    "muted": "#a39fad",
    "line": "#3a3644",
    "panel": "#26232f",
    "accent": "#ff8fbf",
    "palette": ["#ff8fbf", "#ffd166", "#6fb3ff", "#ff6b6b", "#5fd3b6"],
    "font": "PingFang SC, Microsoft YaHei UI, sans-serif",
    "displayFont": "Avenir Next Condensed, sans-serif",
    "radius": 10
  },
  "darkTokens": { "paper": "#121117", "panel": "#1b1922" },
  "images": { "logitech:pro-wireless": "assets/gpw.png" }
}
```

| 字段 | 必需 | 说明 |
|---|---|---|
| `apiVersion` | 是 | 目前是 `1` |
| `id` | 是 | 小写字母、数字、连字符，2~41 个字符，不能和已有主题重复 |
| `name` | 是 | 显示名 |
| `author` / `version` / `license` / `description` | 否 | 显示在「设置 → 主题包」里；`license` 建议填 |
| `tokens` | 否 | 配色和字体，转成下表的 CSS 变量。只写这一项就是一套完整主题（浅色） |
| `darkTokens` | 否 | 深色配色，写法同 `tokens`，只写要变的项，没写的沿用 `tokens`（见内置的「素白」）。没有这一项时，用户选深色也按浅色显示 |
| `tokens.palette` | 否 | 最多 8 个颜色：灯光取色、设备代表色、彩虹循环动画都用它 |
| `images` | 否 | 给设备型号换图，值是包内相对路径（不能含 `..`） |

设备型号 id：`logitech:pro-wireless`、`logitech:m650`、`microsoft:xbox-wireless`、`nintendo:switch-pro`、`keydous:nj98`；其他罗技设备是 `logitech:<名称>`。

## 公开接口（承诺稳定）

### CSS 变量

| 变量 | 来自 | 含义 |
|---|---|---|
| `--paper` | `tokens.paper` | 页面底色 |
| `--ink` | `tokens.ink` | 主文字、线条、深色按钮 |
| `--muted` | `tokens.muted` | 次要文字 |
| `--line` | `tokens.line` | 分隔线、浅边框 |
| `--panel` | `tokens.panel` | 卡片、输入框底色 |
| `--accent` | `tokens.accent`，或用户在外观里选的强调色 | 选中态、强调（少量使用） |
| `--on-accent` | 程序设置 | 放在强调色上的文字颜色（黑或白，按强调色深浅自动选） |
| `--model-body` / `--model-trim` / `--model-cap` | 程序设置 | 内置 3D 模型的机身、按键 / 滚轮、键帽颜色，深浅色下都不变 |
| `--palette-1` … `--palette-8` | `tokens.palette` | 配色 |
| `--font` / `--display` | `tokens.font` / `displayFont` | 正文字体 / 标题字体 |
| `--radius` | `tokens.radius` | 基础圆角（px） |
| `--paper-2`、`--soft`、`--shadow` | 自动派生 | 稍深的底色、柔和底色、阴影 |
| `--ok` / `--warn` / `--bad` | 自动派生 | 电量正常 / 偏低 / 很低的颜色（默认 ink / palette-2 / palette-4） |
| `--device-color` | 已不再设置 | 原来由列表布局设置；用到的话请写回退值，如 `var(--device-color, var(--accent))` |
| `--glow` | 程序设置 | 设备图上的灯光颜色（`[data-part=device-image]` 上） |
| `--titlebar-h` | 程序设置 | Windows 自绘标题栏的高度（没有时为 0）。主题让元素贴窗口顶部时要留出这段，标题栏本身是 `[data-part=titlebar]`，按钮是 `[data-part=window-button]` |

### 结构钩子

主题 CSS 只应该用 `data-part`、`data-state`、`body[data-view]`、`body[data-layout]`、`body[data-theme]`、`html[data-scheme]`（`light` / `dark`，实际用的深浅色）选择元素，不要用内部类名。

**页面**：`app`（页面的根）、`backdrop`（背景层，放装饰用）、`header`、`logo`、`empty`（没有设备）、`toast`、`settings-button`（右上角齿轮）、`settings-card`（设置页的一组设置）。原来的 `theme-picker`（右下角外观面板）已去掉

**设备**：`device-list`、`device-item`、`device-image`（内含 `img`，或没有图时的 `svg`）、`battery`、`meter`（电平表式电量）、`info`、`card`（小卡片）、`device-name`（设备大标题）、`rename`（标题旁的改名按钮）

**设置**：`panel`（设置区域）、`tabs`、`tab`、`segmented`、`option`、`button`、`slider`、`swatches`、`notice`、`overview`、`lighting`、`unified-light`（灯光页的「所有设备统一灯光」）、`performance`、`gamepad`、`bindings`、`bind-row`、`bind-editor`、`keyboard`、`key`、`knob`

**装饰件**：`chip`、`tag`

**展台**：`select-stage`（设备展示区）；详情页的「自定义」分区是 `personalize`

**已去掉**（随消息框、列表布局一起，2026-12）：`vn-dialog`、`vn-name`、`choice`、`setlist-profile`、`photo-frame`、`tape`、`stamp`、`ticket`

**状态**（`data-state` 可能有多个值，用 `~=` 匹配）：`selected`、`low-battery`、`critical`、`charging`、`lit`、`custom`；设备图上还有灯效名 `static` / `breathe` / `cycle` / `custom`；提示条出错时是 `error`。

## 安全限制

- 不执行主题里的任何脚本；`theme.json` 只当数据读。
- 主题 CSS 里的 `@import` 会被删掉；`url()` 只保留包内相对路径和 `data:`，其余改成 `none`。
- 程序的内容安全策略（CSP）禁止加载任何网络资源；本地文件只允许读主题文件夹。

## 以后可能加

- v2：第三方布局。布局需要 JS，计划放进沙盒 iframe，只能通过受限的消息接口读设备状态、发设置请求，并由用户逐项授权。
- 主题市场 / 一键分享；导入 `.zip`；改文件后自动刷新。

---

# 开源状态

1. **设备图片**：厂商产品图版权归厂商，已在 `.gitignore` 里排除。没有图时显示内置线稿；用户可以自己放图，主题也可以带图（主题作者要自己确认图片授权）。
2. **键盘键位数据**（`app/ui/js/keyboards/layouts.js`）：我们自己按标准配列整理的模板（单位 u）加各键盘的差异，键码是 HID 标准键码和设备协议里的编码（事实）。原来从 Keydous 网页驱动读出的 NJ98 坐标表已删除（2026-12-05）。
3. **协议实现**：罗技部分参考了 Solaar（GPL-2.0-or-later）和 libratbag（MIT）的公开资料，代码自行编写；Keydous 部分以后同样只参考、自行实现。
4. **许可证**：GPL-3.0-or-later，全文见仓库根目录 `LICENSE`。主题包是数据，作者可以自选许可证。
