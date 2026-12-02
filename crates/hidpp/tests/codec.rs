//! HID++ 报文编解码测试。
//! 期望值来自 Solaar（lib/logitech_receiver/base.py、hidpp20.py）和
//! libratbag（src/hidpp20.c）里的报文格式，不按本实现的逻辑推算。

use hidpp::codec::*;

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
