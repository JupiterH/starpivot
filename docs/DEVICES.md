# 设备支持是怎么做的

星枢读设备分三层：

| 层 | 位置 | 作用 |
|---|---|---|
| 协议库 | `crates/hidpp` | 罗技 HID++ 的报文编解码和 HID 通道，不关心界面 |
| 设备层 | `crates/periph` | 统一的设备模型（`DeviceInfo`）、驱动链（`Driver`）和入口（`Hub`） |
| 界面 | `app/` | 只和 `Hub` 打交道：`poll` 读一轮，`apply` 改设置 |

这套结构参考了两个同类项目：

- **BatteryHub**（Rust，Windows）：每轮枚举一次 HID 设备，把同一份列表交给一条驱动链，每个品牌一个驱动文件；枚举结果缓存复用，到时间或插拔后才重新枚举。
- **myfinder-device-battery**（Python，Windows）：协议简单的设备不写代码，而是写一份经过严格校验的 JSON 数据（「方案族」），由一个通用解释器执行。它能支持上百款设备，主要靠这个办法。

## 驱动链

`crates/periph/src/drivers/`，按顺序执行：

1. **logitech**：罗技 HID++。接收器先读配对寄存器（0xB5），只 ping 真正配对过的槽位；设备的 key 用 unit id（0x0003），换接收器、换线连都不变；设备睡着时保留上一次的读数，显示为灰色。
2. **playstation**：索尼 DualSense / DUALSHOCK 4。只听手柄自己发来的输入报告，不向手柄发任何东西。
3. **rongyuan**：容源方案键盘（目前是 Keydous NJ98），有线（3151:4015）和 2.4G 接收器（3151:4011）都支持。只向型号表里列出的 VID/PID 的厂商集合发命令，先读设备 ID（0x8F）认型号，认得才继续读电量（0x83）和回报率（0x84）。能改回报率（0x04）、整体灯效（0x07：关、常亮、呼吸、霓虹循环）和自定义单键灯色，写完反复读回直到读到写入的值；**这些都会存进键盘**，和罗技只写临时值不同。不动键位和宏。
   - 代码分三块（`drivers/rongyuan/`）：`family.rs` 是芯片方案（命令号、报文布局、时序，目前只有 yc500），`models.rs` 是型号表（设备 ID、VID/PID、有哪些功能、单键灯光矩阵），`mod.rs` 是按方案和型号收发报文的通用逻辑。**同方案的新型号只在 `models.rs` 的 `MODELS` 里加一条**；新方案要有真机抓包验证后，在 `family.rs` 加一份配置。型号没列的功能不读也不写。背景见 [ADR 0001](adr/0001-keyboard-adaptation.md)。
   - 经接收器：命令格式和有线一样，接收器转给键盘；等约 150 ms 后发 0xFC 取回复，再读特性报告。先用 0xF7 问接收器键盘在不在线（只问接收器，不唤醒键盘）。
   - 自定义按键灯色：灯效模式 13，选项字节高 4 位是第几套（NJ98 有 5 套）。0x8C 分 6 块读**当前那一套**的颜色图（每键 3 字节，按键盘矩阵顺序）；0x14 改一个键（参数：套号、矩阵序号，RGB 在校验之后）；0x0C 分 7 块整张写当前那一套。经接收器时：读颜色图每块的第 0 字节偶尔被清成 0，要多读几次合并；连续写入太快会丢（200 ms 以上才稳），而且写入没有回应，所以逐键写间隔 250 ms、超过 8 个键改用整张写，写完都读回核对。程序每一套第一次读或改时把原来的颜色备份到数据目录 `key-color-backups/`，可以恢复。
   - 键盘的 key 由设备 ID 确定（`rongyuan:1021`），同一把键盘的有线和 2.4G 连接显示为同一张卡片。同时识别到两把同型号键盘时，第二把的 key 附加连接位置的短哈希（`rongyuan:1021#xxxxxxxx`），两者的卡片、颜色缓存和灯色备份相互独立。同一连接方式下，先连接的键盘保留原有 key；有线与 2.4G 之间仍以有线优先，即一把键盘使用 2.4G 时若另一把接入有线，原有 key 归有线连接的键盘所有。连接位置仅保存在内存中，程序重启后按识别顺序重新分配。经接收器认出键盘、或者键盘插着线时，rongyuan 会**认领**这个接收器（`Driver::claimed_ids`），后面的 families 数据就不再把它显示成「2.4G 键盘」。
   - **接收器不转发查询时的提示**：2026-12-29 实测到一次，接收器连续插了 6 天后，0xF7 状态仍报告键盘在线、电量照常更新，键盘也能打字，但 0x8F / 0x83 / 0x84 / 0x87 经 0xFC 取回的回复全是 0；只开关键盘没有恢复，重新插拔接收器后马上恢复，根因不明。这时驱动认不出型号，键盘由 families 显示成只有电量的「2.4G 键盘」。rongyuan 按接收器记录连续几轮没有回应，满 3 轮且至少过了 10 秒才提示（避免键盘刚唤醒时误报；键盘睡着的那几轮不计数也不清零，有回应或接收器拔掉就清零）。接收器 ID 多家共用，不回应也可能是别的方案的键盘，所以分两种说法：接收器插上以后、这次运行里在它上面认出过已支持的型号，才说「可能卡住了，请重新插拔接收器」，主页卡片上也写一句；否则只在详情里说明可能是还不支持的键盘，用的是 NJ98 时再重新插拔。插着几个同样 ID 的接收器时，都不回应才提示。整个判断只用原有的读命令，不写键盘。提示经 `Driver::notices` 交给 Hub，附到这个 VID/PID 的所有卡片上（`DeviceInfo::notice`）；诊断信息里也会写明是「在线但没有回应」。
   - **没实机验证过的写入默认关闭**：型号条目按连接方式（有线、接收器）记下每项功能验证到哪一步（`Tested::No` / `Read(日期)` / `ReadWrite(日期)`）。只有「读写」验证过的才给修改控件，驱动的 `apply` 也会拒绝其余写入；没验证过的功能照常读，界面上说明哪些暂时不开放（`DeviceInfo::unverified`）。验证一项，就改型号表里的一项，并同步下面的验证表（测试会核对两边一致）。

     <!-- 容源验证表开始：和 crates/periph/src/drivers/rongyuan/models.rs 的 MODELS 一致，由那里的测试核对 -->
     | 型号 | 连接 | 电量 | 回报率 | 灯效 | 单键灯色 |
     |---|---|---|---|---|---|
     | Keydous NJ98 | 有线 3151:4015 | 读（2026-12-02） | 读写（2026-12-02） | 读写（2026-12-02） | 读写（2026-12-05） |
     | Keydous NJ98 | 2.4G 接收器 3151:4011 | 读（2026-12-03） | 读写（2026-12-03） | 读写（2026-12-03） | 读写（2026-12-04） |
     <!-- 容源验证表结束 -->

     「未验证」的写入不开放；「—」是型号没有这项功能。
4. **families**：JSON 数据描述的设备（见下文）。只补漏：前面的驱动已经读到或认领的 VID/PID 不再显示。
5. **system**：系统自己知道的电量。macOS 读 `ioreg` 的 `BatteryPercent`；Windows 读已配对、已连接的蓝牙 LE 设备的标准电池服务（GATT 0x180F），VID/PID 取自设备信息服务的 PnP ID。只用来补漏：前面的驱动已经读到的同一设备（VID/PID 相同）不会重复显示。
6. **usb**：没有电池、也没有专用驱动的 USB 有线外设（鼠标、键盘、耳机、手柄），让设备列表完整。只看系统枚举出来的 HID 信息，不打开设备、不发命令；按标准用途（鼠标、键盘、手柄）判断类型，只有媒体键的设备名字像耳机就当耳机；跳过无线接收器、只有厂商自定义用途的设备（灯光控制器等）和非 USB 设备。和 system 一样只补漏。

`Hub` 还负责：

- 缓存 HID 设备列表，最长 10 分钟或手动刷新时才重新枚举；改设置时不重新枚举；
- 一台设备这一轮没出现、但 10 分钟内还在过，就保留它的读数，标成离线；
- 改设置时如果 HID 句柄失效（拔插过），重新枚举后再试一次；
- 记电量历史（`history.rs`，存在数据目录的 `history.json`）并给每台在线设备填上剩余时间估算；
- `hid_fingerprint()`：重新枚举并返回设备列表的指纹。桌面端每 3 秒比较一次，变了就马上读一轮（实测每次约 2 ms）；
- `diagnostics()`：诊断信息，给用户复制去申请支持新设备（界面「复制诊断信息」，配 `.github/ISSUE_TEMPLATE/new-device.yml`）。包括星枢和系统版本、已显示的设备、各驱动的只读查询（`Driver::diagnose`，例如容源向 VID 3151 的厂商集合问设备 ID）、没有专用驱动的 USB / 蓝牙 HID 设备（只由 usb、system 通用驱动显示的也算）。不含序列号和系统路径。

### Windows 动态光效

`Hub::dynamic_lighting()`（`crates/periph/src/dynamic_lighting.rs`）返回灯光正由 Windows 动态光效管着的在线设备，灯光页据此提示。只读取系统信息，不向设备发送任何内容，也不修改系统设置。以下两个条件同时成立才算：

1. 设备在系统中有 HID LampArray 集合（用途页 0x59、用途 0x01，微软的 [`LampArray`](https://learn.microsoft.com/en-us/windows/apps/develop/devices-sensors/lighting-dynamic-lamparray) 接口也按此枚举）。按 VID/PID 和星枢的设备对应；接在罗技接收器后面的设备用无线产品 ID（`DeviceInfo::wpid`）比较，因为该集合是罗技服务另建的虚拟设备，PID 与接收器不同。
2. 动态光效处于开启状态：`HKCU\Software\Microsoft\Lighting` 的 `AmbientLightingEnabled` 不为 0，且该设备自己的开关（`Devices\<设备实例>` 下的同名值）没有关闭。

依据和限制（2026-12-29，Windows 11 内部版本 26300）：

- 微软没有公开「当前由谁控制灯光」的接口。`LampArray.IsAvailable` 表示**本进程**能否控制，不能用于判断。
- 上述注册表值没有写入微软的文档。依据是系统设置页的处理模块 `SettingsHandlers_Lighting.dll` 和 `Windows.Devices.Lights.dll` 都使用它。读不到时不提示；以后的 Windows 版本若改变它的含义，需要重新核对。
- 罗技的[说明](https://support.logi.com/hc/articles/20684693000471)：动态光效开启时由 Windows 控制灯光，G HUB 中的灯光设置会被锁住。
- 已在 G Pro Wireless（接收器 046D:C539，LampArray 046D:4079）上验证；有线和蓝牙连接没有验证。

### 灯光方案文件

「灯光 → 编辑灯光 → 方案」里的「导出」把全部方案存成一个 JSON 文件，「导入」读回来。格式和检查规则写在 `crates/periph/src/schemes.rs` 开头：`format` 固定为 `starpivot-light-schemes`，`version` 目前是 1。有一处不对就整个文件都不导入，已有的方案不受影响；完全相同的方案会跳过，同名但内容不同的在名字后加编号。单键方案按 `layout`（键位数据名）只给同一种键盘使用。

### 新增一个驱动

要接新的键盘，先看 [ADR 0001：键盘怎么适配](adr/0001-keyboard-adaptation.md)：协议按芯片方案写一次，型号和键位靠数据。


协议复杂、或者要写设备（DPI、灯光）时，写一个驱动：

1. 在 `crates/periph/src/drivers/` 新建一个模块，实现 `Driver`：`id()`、`poll()`，需要时实现 `apply()`；
2. 在 `poll()` 里遍历 `ctx.api.device_list()`，按 VID/PID/用途页挑出自己的设备，读出来组装 `DeviceInfo`；
3. 加进 `drivers::builtin()` 的列表；
4. 解析报文的部分写成纯函数，并为它写单元测试（期望值来自公开资料，不要按自己的实现推算）。

## 用 JSON 描述设备

只读电量、协议是「发一条报文（或只听），在回包固定位置取一个字节」的设备，不用改代码。把 JSON 文件放进设备数据文件夹，重启星枢就会加载：

- 程序内：「设置」→「设备数据」→「打开设备数据文件夹」
- macOS：`~/Library/Application Support/com.jupiterh.starpivot/devices/`
- Windows：`%APPDATA%\com.jupiterh.starpivot\devices\`

加载失败的文件及其原因会显示在设置页的「设备数据」卡片中。命令行可以用 `PERIPH_DEVICES_DIR=<文件夹> cargo run -p periph-cli -- families` 检查。

格式和 myfinder-device-battery 的 schema 1 相同，所以它的数据文件可以直接拿来用。一个例子（Lofree Flow Lite84，内置数据之一）：

```json
{
  "schema": 1,
  "id": "lofree_flow",
  "name": "Lofree Flow Lite84 2.4G",
  "kind": "keyboard",
  "verificationLevel": "C",
  "source": { "project": "…", "url": "…", "license": "…", "evidence": "…" },
  "devices": [
    { "vendorId": "05AC", "productId": "024F", "name": "Lofree Flow Lite84", "productString": "2.4G Wireless Receiver" }
  ],
  "interface": 1,
  "collections": [{ "usagePage": "FF02", "usage": "0002" }],
  "reports": {
    "input":  { "id": "08", "length": 17 },
    "output": { "id": "08", "length": 17 }
  },
  "reads": [
    {
      "name": "battery",
      "transport": "output",
      "request": "08 04 00 00 00 80 00 00 00 00 00 00 00 00 00 00 C9",
      "timeoutMs": 800,
      "reply": {
        "length": 17,
        "match": [{ "at": 0, "eq": "08" }, { "at": 1, "eq": "04" }],
        "checksum": { "sum": [0, 17], "equals": "55" },
        "percent": { "at": 6, "min": 1, "max": 100 },
        "charging": { "at": 7, "eq": "01" }
      }
    }
  ]
}
```

### 字段

| 字段 | 说明 |
|---|---|
| `id` | 唯一标识，字母、数字、`_`、`-`；和已有数据重复会被拒绝 |
| `kind` | `mouse` / `keyboard` / `headset` / `gamepad` / `other` |
| `verificationLevel` | `A` 已实机验证、`B` 部分验证、`C` 未验证；界面上会显示 |
| `devices` | 型号列表：`vendorId`、`productId`（四位十六进制）、显示名 `name`，可选 `productString`（产品名必须完全一致） |
| `sharedIds` | 可选，`true` 表示这些 ID 被多个品牌共用（同一家方案商的接收器，例如容源 3151:4011 既是 AJAZZ AK870 也是 Keydous NJ98）。这时界面不显示 `name` 里的型号和品牌，只显示「2.4G 键盘」「蓝牙鼠标」「有线鼠标」这类名字，`name` 写进来源说明供参考；用户可以自己改名。myfinder 数据里的 `preferProductName` 视同这个字段 |
| `interface` | 可选，USB 接口号 |
| `collections` | HID 集合（用途页、用途），**只能是厂商自定义用途页 FF00 以上** |
| `reports` | 用到的报告：`input`、`output`、`feature`，各有 `id`（报告 ID）和 `length`（含 ID 字节） |
| `reads` | 读法，按顺序尝试；能用的那种会被记住，下次先试 |

每种读法：

| 字段 | 说明 |
|---|---|
| `transport` | `output`：写输出报告，再读输入报告；`feature`：发特性报告，再取回；`featureGet`：只取特性报告；`listen`：只听，不发 |
| `request` | 请求字节（十六进制，空格分隔），**首字节必须是对应报告的 ID**，不超过报告长度，不足补 0 |
| `timeoutMs` / `maxReads` | 最多等多久（≤ 3000）、最多看几份报告（≤ 64） |
| `gate` | 可选：先发一条请求确认设备在线（`online` 规则成立）再读；`offline` 规则成立表示设备睡着了 |
| `reply` | 回包规则，见下 |

回包规则（下标从 0 开始；报告 ID 为 0 时，读到的输入报告不带 ID 字节）：

| 字段 | 说明 |
|---|---|
| `length` | 回包长度必须等于这个值 |
| `match` | 必须成立的字节规则，`{"at": 位置, "eq": "值", "mask": "掩码"}`，判断 `字节 & 掩码 == 值` |
| `spans` | 一段字节的取值范围，`{"at", "count", "min", "max"}` |
| `checksum` | `{"sum": [开始, 结束), "equals": "值"}` 或 `xor`，按字节相加（取低 8 位）或异或 |
| `asleep` | 任一规则成立表示设备在睡觉 |
| `percent` | 电量所在字节：`{"at", "min", "max", "mask"}`，不在范围内不算读数 |
| `charging` / `chargingAlways` | 充电状态所在的规则；或者这种回包一律表示在充电 |
| `variants` | 回包有几种布局时用：每种写 `when`（成立时用这种）、`percent`、`charging`、`asleep`、`require` |

规则列表既可以写成数组，也可以只写一个对象。

### 安全约束

为了不让一份写错（或恶意）的数据损坏设备，解释器只允许读：

- 只有上面四种读法，没有任意的会话帧或写入序列；
- 只碰厂商自定义集合，不会向键盘、鼠标的标准集合发东西；
- 请求首字节必须是声明的报告 ID，长度受限；
- 回包必须通过全部规则才算读数，请求被原样回显不算；
- 出现未知字段时整份文件被拒绝（避免把更宽松的规则悄悄忽略掉）；
- 一种读法连续出错 3 次就停用。

DPI、灯光等写操作不能用数据描述，要写专用驱动。

## 已知限制

- Windows 上的系统蓝牙电量仅支持已配对且已连接的蓝牙 LE 设备（WinRT GATT 电池服务），目前仅在 Xbox 无线控制器上完成实机验证。
- myfinder 的 `standAsideFor`（厂商软件运行时让路）和 `dpi`（只读 DPI）两个字段目前被忽略。
- 罗技 HID++ 1.0 老设备（没有功能表，只能读寄存器 0x0D / 0x07）还没支持。
