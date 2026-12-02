//! HID++ 2.0 报文的编码和解码。只处理字节，不碰设备 IO。

/// 本程序轮流使用的软件 ID（1..=15）。回包会带回这个值，用来认出自己的请求。
///
/// 必须轮换：根功能的回包里不写是哪个功能号，如果上一个请求超时后回包才到，
/// 固定 ID 会让它被当成下一个请求的答案（拿错功能索引，把别的数据当成电量）。
/// 参考 BatteryHub logitech.rs、myfinder logitech.py 的同类处理。
pub const SW_IDS: [u8; 6] = [0x0A, 0x0B, 0x0C, 0x0D, 0x0E, 0x0F];

/// 取下一个软件 ID（全进程共用一个计数器）。
pub fn next_sw_id() -> u8 {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static TURN: AtomicUsize = AtomicUsize::new(0);
    SW_IDS[TURN.fetch_add(1, Ordering::Relaxed) % SW_IDS.len()]
}

pub const REPORT_SHORT: u8 = 0x10;
pub const REPORT_LONG: u8 = 0x11;
pub const SHORT_LEN: usize = 7;
pub const LONG_LEN: usize = 20;

/// 直连设备（USB 线、蓝牙）用的设备索引。
pub const DEVICE_DIRECT: u8 = 0xFF;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub device: u8,
    pub feature_index: u8,
    pub function: u8,
    pub params: Vec<u8>,
}

impl Request {
    pub fn new(device: u8, feature_index: u8, function: u8, params: &[u8]) -> Self {
        assert!(function < 16, "HID++ function id is 4 bits");
        assert!(params.len() <= LONG_LEN - 4, "too many params");
        Self { device, feature_index, function, params: params.to_vec() }
    }

    fn func_byte(&self, sw_id: u8) -> u8 {
        (self.function << 4) | (sw_id & 0x0F)
    }

    pub fn to_bytes(&self, sw_id: u8) -> Vec<u8> {
        self.encode(sw_id, self.params.len() > SHORT_LEN - 4)
    }

    /// 一律用 20 字节长报文（蓝牙连接时需要）。
    pub fn to_bytes_long(&self, sw_id: u8) -> Vec<u8> {
        self.encode(sw_id, true)
    }

    fn encode(&self, sw_id: u8, long: bool) -> Vec<u8> {
        let len = if long { LONG_LEN } else { SHORT_LEN };
        let mut b = vec![0u8; len];
        b[0] = if long { REPORT_LONG } else { REPORT_SHORT };
        b[1] = self.device;
        b[2] = self.feature_index;
        b[3] = self.func_byte(sw_id);
        b[4..4 + self.params.len()].copy_from_slice(&self.params);
        b
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// 对上请求的正常回包，内容是第 4 字节起的参数。
    Ok(Vec<u8>),
    /// 设备或接收器返回的错误码。
    Error(u8),
    /// 和这个请求无关的报文（通知、别的设备的回包等）。
    Unrelated,
}

pub fn parse_reply(req: &Request, sw_id: u8, raw: &[u8]) -> Reply {
    if raw.len() < SHORT_LEN || !matches!(raw[0], REPORT_SHORT | REPORT_LONG) || raw[1] != req.device {
        return Reply::Unrelated;
    }
    let fb = req.func_byte(sw_id);
    // HID++ 2.0 错误（0xFF）和 HID++ 1.0 错误（0x8F）格式相同
    if (raw[2] == 0xFF || raw[2] == 0x8F) && raw[3] == req.feature_index && raw[4] == fb {
        return Reply::Error(raw[5]);
    }
    if raw[2] == req.feature_index && raw[3] == fb {
        return Reply::Ok(raw[4..].to_vec());
    }
    Reply::Unrelated
}

// ---------- HID++ 1.0 寄存器（只用于读接收器的配对信息） ----------

/// 读长寄存器的子 ID。
pub const SUB_GET_LONG_REGISTER: u8 = 0x83;

/// 读寄存器请求：10 <设备> <子 ID> <寄存器> <参数 x3>，一律用短报文。
pub fn register_request(device: u8, sub_id: u8, register: u8, params: [u8; 3]) -> Vec<u8> {
    vec![REPORT_SHORT, device, sub_id, register, params[0], params[1], params[2]]
}

/// 寄存器回包：Ok 是第 4 字节起的数据，Error 是错误码（10 <设备> 8F <子 ID> <寄存器> <错误码>）。
pub fn parse_register_reply(device: u8, sub_id: u8, register: u8, raw: &[u8]) -> Reply {
    if raw.len() < SHORT_LEN || !matches!(raw[0], REPORT_SHORT | REPORT_LONG) || raw[1] != device {
        return Reply::Unrelated;
    }
    if raw[2] == 0x8F && raw[3] == sub_id && raw[4] == register {
        return Reply::Error(raw[5]);
    }
    if raw[2] == sub_id && raw[3] == register {
        return Reply::Ok(raw[4..].to_vec());
    }
    Reply::Unrelated
}
