// 单键涂色的共享画笔。灯光页的单键编辑器把当前的画笔登记在这里；3D 键盘模型在键帽上涂色时用同一支笔，
// 涂完（松手）也走编辑器的同一个提交流程，所以 2D 和 3D 两边的颜色、写入规则完全一样。
// 每次重画页面先清掉（main.render），编辑器在页面上时再登记，离开灯光页 3D 模型就不能涂了。
//
// 画笔：{ begin(), paintKey(code), end() }。begin 开始一笔，paintKey 涂一个键（键码同键位数据），
// end 结束这一笔并把改到的键交出去写进设备。

// 设备页的详情卡片收起时，灯光页虽然还在（只是藏着），也不能在 3D 模型上涂：这时点模型是展开卡片
let painter = null, enabled = true;

export const setPainter = (p) => { painter = p; };
export const getPainter = () => (enabled ? painter : null);
export const setPaintingEnabled = (on) => { enabled = on; };
