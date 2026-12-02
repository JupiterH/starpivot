# three.js（第三方，MIT）

- 版本：0.187.0，来自 npm 包 `three@0.187.0`（`npm pack three@0.187.0`），许可证见同目录 LICENSE。
- `build/`：`three.module.js`、`three.core.js` 原样复制。
- `addons/`：从包里的 `examples/jsm/` 复制用到的几个文件（OrbitControls、GLTFLoader、RoundedBoxGeometry、RoomEnvironment 及其依赖），只把 `from 'three'` 改成相对路径
  `from '../../build/three.module.js'`（界面的安全策略不允许内联 importmap），其余未改动。

升级：换成新版本的同名文件，重做上面的替换，然后在浏览器预览和程序里各看一遍 3D 设备。
