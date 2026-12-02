//! 量一次插拔检测（重新枚举 HID 设备并算指纹）要多久：cargo run --release -p periph --example hotplug_cost
fn main() {
    let mut hub = periph::Hub::new(None).expect("hidapi 初始化失败");
    let n = 20;
    let start = std::time::Instant::now();
    let mut fp = 0;
    for _ in 0..n {
        fp = hub.hid_fingerprint();
    }
    println!("平均每次 {:?}（指纹 {fp:016x}）", start.elapsed() / n);
}
