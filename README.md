# livedesk · 《风起的花坡》

超轻量级 Rust + `wgpu` 互动童话桌面壁纸引擎（Windows 优先，Linux 可直接窗口预览）。

## 特性

- **极致轻量与低系统开销**：Release 体积约 **4.3 MB**，无 WebView / 无游戏引擎 / 无 `tokio`；使用 `ControlFlow::WaitUntil` 按需降帧（不调用 `timeBeginPeriod(1)`），全屏游戏/视频自动停帧（`0% GPU`）。
- **三级渲染器自动降级**：启动按 **独显 → 核显 → 虚拟 GPU → 软件渲染（Windows DX12 WARP / Linux Vulkan llvmpipe）** 顺序选卡与故障降级，优先探测主后端避免多余 EGL/GL 初始化。
- **五时段连续光影**：由系统真实时间平滑插值驱动 **清晨 / 上午 / 下午 / 黄昏 / 夜晚**（跨午夜无缝衔接）。
- **原始神秘氛围与沉浸花框**：中景克制留白、动态 LUT 流动山雾与斜光束，搭配强视差环抱前景花框、花瓣背光透光、露珠高光及鼠标拂花/涟漪互动。
- **Windows 桌面深度适配**：兼容 Win10 与 Win11 24H2 双模式 `WorkerW` 嵌入、电池省电降帧与无钩子 `GetCursorPos` 低频采样。
- **零 CPU 粒子开销**：飘落花瓣与夜光萤火虫全在 GPU 顶点着色器无状态实例化渲染。

## 快速运行

```bash
# 构建 Release
cargo build --release

# 跟随真实时间预览
./target/release/livedesk --preview

# 60 秒快进体验完整一天
./target/release/livedesk --preview --hour 5.5 --time-speed 1440

# 指定渲染档位（auto / igpu / cpu）
./target/release/livedesk --preview --tier igpu
./target/release/livedesk --preview --tier cpu
```

## 预览快捷键

- `1`–`5`：清晨 / 上午 / 下午 / 黄昏 / 夜晚
- `0` / `R`：恢复跟随系统真实时间
- `T`：开关 24 小时快进演示（60 秒逛完一天）
- `Space`：暂停 / 继续
- `F`：切换微风强度
- `M`：开关雾中远方神秘微光
- 鼠标移动：阻尼视差 + 拂花互动；左键点击：微风涟漪
- `Esc` / `Q`：退出

## 资源替换

当前内置零依赖程序化多层 WGSL 场景；后续替换 4K 正式分层美术资产请参考 [assets/README.md](assets/README.md)。
