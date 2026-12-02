//! HID++ 报文编解码测试。
//! 期望值来自 Solaar（lib/logitech_receiver/base.py、hidpp20.py）和
//! libratbag（src/hidpp20.c）里的报文格式，不按本实现的逻辑推算。

use hidpp::codec::*;

/// 测试里固定用 0x0A，便于对照报文。
const SW_ID: u8 = 0x0A;

#[test]
fn short_request_to_receiver_slot() {
    // 向接收器 1 号槽位的设备查询 0x1000 功能的索引：
    // 根功能(索引 0)、函数 0、软件 ID 0xA，参数是功能号大端 0x10 0x00
    let r = Request::new(0x01, 0x00, 0x0, &[0x10, 0x00]);
    assert_eq!(r.to_bytes(SW_ID), vec![0x10, 0x01, 0x00, 0x0A, 0x10, 0x00, 0x00]);
}

#[test]
fn long_request_when_params_exceed_short() {
    // 参数超过 3 字节就要用 20 字节长报文（0x11），不足补零
    let params = [0u8, 1, 2, 3];
    let r = Request::new(0xFF, 0x07, 0x3, &params);
    let b = r.to_bytes(SW_ID);
    assert_eq!(b.len(), 20);
    assert_eq!(&b[..8], &[0x11, 0xFF, 0x07, 0x3A, 0, 1, 2, 3]);
    assert!(b[8..].iter().all(|&x| x == 0));
}

#[test]
fn bluetooth_forces_long_report() {
    // 蓝牙连接的罗技设备只认 0x11 长报文，短请求也要补成 20 字节
    let r = Request::new(0xFF, 0x00, 0x1, &[]);
    let b = r.to_bytes_long(SW_ID);
    assert_eq!(b.len(), 20);
    assert_eq!(&b[..4], &[0x11, 0xFF, 0x00, 0x1A]);
}

#[test]
fn parse_matching_response() {
    let req = Request::new(0x01, 0x00, 0x0, &[0x10, 0x00]);
    // 设备回包：0x1000 在索引 0x06
    let raw = [0x11, 0x01, 0x00, 0x0A, 0x06, 0x00, 0x01, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    match parse_reply(&req, SW_ID, &raw) {
        Reply::Ok(params) => assert_eq!(params[0], 0x06),
        other => panic!("expected Ok, got {other:?}"),
    }
}

#[test]
fn parse_hidpp20_error() {
    let req = Request::new(0x01, 0x05, 0x1, &[]);
    // HID++ 2.0 错误：功能索引位是 0xFF，后面是原请求的索引、函数字节、错误码
    let raw = [0x11, 0x01, 0xFF, 0x05, 0x1A, 0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    assert_eq!(parse_reply(&req, SW_ID, &raw), Reply::Error(0x02));
}

#[test]
fn parse_hidpp10_error_means_device_offline() {
    let req = Request::new(0x01, 0x00, 0x1, &[]);
    // HID++ 1.0 错误 0x8F：设备不在线时接收器会这样答
    let raw = [0x10, 0x01, 0x8F, 0x00, 0x1A, 0x09, 0x00];
    assert_eq!(parse_reply(&req, SW_ID, &raw), Reply::Error(0x09));
}

#[test]
fn unrelated_report_is_ignored() {
    let req = Request::new(0x01, 0x00, 0x0, &[0x10, 0x00]);
    // 别的设备（槽位 2）的通知
    let raw = [0x10, 0x02, 0x04, 0x00, 0x00, 0x00, 0x00];
    assert_eq!(parse_reply(&req, SW_ID, &raw), Reply::Unrelated);
}

#[test]
fn software_id_rotates() {
    // 连续两次取到的软件 ID 不同，且都在 1..=15 范围内
    let a = next_sw_id();
    let b = next_sw_id();
    assert_ne!(a, b);
    assert!(SW_IDS.iter().all(|&x| (1..=15).contains(&x)));
}

#[test]
fn late_reply_for_other_sw_id_is_unrelated() {
    // 上一个请求（软件 ID 0xB）超时后才到的回包，不能当成这次（0xC）的答案
    let req = Request::new(0x01, 0x00, 0x0, &[0x10, 0x04]);
    let late = [0x11, 0x01, 0x00, 0x0B, 0x05, 0x00, 0x00, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    assert_eq!(parse_reply(&req, 0x0C, &late), Reply::Unrelated);
    assert_eq!(parse_reply(&req, 0x0B, &late), Reply::Ok(late[4..].to_vec()));
}

#[test]
fn register_read_pairing_info() {
    // 读接收器 0xB5 寄存器 0x20（1 号槽位配对信息），Solaar receiver.py 的报文
    assert_eq!(register_request(0xFF, SUB_GET_LONG_REGISTER, 0xB5, [0x20, 0, 0]), vec![0x10, 0xFF, 0x83, 0xB5, 0x20, 0, 0]);
    let ok = [0x11, 0xFF, 0x83, 0xB5, 0x20, 0x08, 0x08, 0x40, 0x7D, 0, 0, 0x02, 0, 0, 0, 0, 0, 0, 0, 0];
    assert_eq!(parse_register_reply(0xFF, 0x83, 0xB5, &ok), Reply::Ok(ok[4..].to_vec()));
    // 空槽位：10 FF 8F 83 B5 <错误码>
    let err = [0x10, 0xFF, 0x8F, 0x83, 0xB5, 0x03, 0x00];
    assert_eq!(parse_register_reply(0xFF, 0x83, 0xB5, &err), Reply::Error(0x03));
}

#[cfg(feature = "hidapi")]
mod transport {
    use hidpp::transport::*;

    #[test]
    fn windows_collections_of_one_receiver_share_an_instance() {
        // 同一接收器的 Col01（短）和 Col02（长）只差最后的集合编号
        let short = r"\\?\HID#VID_046D&PID_C52B&MI_02&Col01#7&1234abcd&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        let long = r"\\?\HID#VID_046D&PID_C52B&MI_02&Col02#7&1234abcd&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        let other = r"\\?\HID#VID_046D&PID_C52B&MI_02&Col01#7&9999ffff&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        assert_eq!(physical_id(short), physical_id(long));
        assert_ne!(physical_id(short), physical_id(other));
        // macOS 的路径原样保留
        assert_eq!(physical_id("DevSrvsID:4294970123"), "DevSrvsID:4294970123");
    }

    #[test]
    fn pairing_registers() {
        // Unifying 0xB5 0x20：wpid 在第 3、4 字节（大端）
        assert_eq!(
            parse_pairing(0x20, &[0x20, 0x08, 0x08, 0x40, 0x7D, 0, 0, 0x02, 0, 0, 0, 0, 0, 0, 0, 0]),
            Some((0x407D, None))
        );
        assert_eq!(parse_pairing(0x21, &[0x21, 0, 0, 0, 0, 0, 0, 0]), None);
        // 0x30：序列号
        assert_eq!(parse_ext_pairing(0x30, &[0x30, 0x12, 0x34, 0x56, 0x78, 0, 0]), Some(0x12345678));
        // Bolt 0x51：[子寄存器][类型][wpid 低][wpid 高][序列号 x4]
        assert_eq!(parse_bolt_pairing(0x51, &[0x51, 0x02, 0x8D, 0xB0, 0xAA, 0xBB, 0xCC, 0xDD]), Some((0xB08D, Some(0xAABBCCDD))));
    }
}
