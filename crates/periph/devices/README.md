# 内置设备数据

这里的 JSON 文件描述了「发一条报文、在回包里取电量」类设备的读法，由 `crates/periph/src/drivers/families.rs` 解释执行。格式说明见 [docs/DEVICES.md](../../../docs/DEVICES.md)。

## 来源

全部取自 [wushuai0802/myfinder-device-battery](https://github.com/wushuai0802/myfinder-device-battery)（AGPL-3.0-only）的 `engine/families/builtin/`，提交 `14cea9ee9d35e69730b63fbd81a650a83540a975`（2026-12-02），文件内容未改动。每个文件的 `source` 字段写明了协议的上游出处和许可证（BrimDeck Apache-2.0、HaloBattery MIT、OpenRazer GPL-2.0 等），这些都只是协议事实。

没有带入的：

- `xiberia.json`、`xiberia_k03s_c001.json`：原项目对它们有专门的代码处理（只允许一个 FF90 集合、请求回显的特殊判断），通用解释器没有这些保护，先不带。

原项目把这些数据都标为 **C 级（待实机验证）**，星枢同样没有实机验证过，界面上会显示「未实机验证」。

## 更新

上游新增或修改数据后，把对应文件复制过来，加进 `families.rs` 的 `BUILTIN` 列表，然后运行 `cargo test -p periph`（会检查所有内置数据都能通过校验）。
