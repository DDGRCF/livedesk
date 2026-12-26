# livedesk 工程约束

当前版本使用 Rust 和 wgpu。

## 安全与仓库管理

- 禁止新增 `unsafe` 或绕过 lint，纯安全模块建议声明 `#![forbid(unsafe_code)]`。
- 冻结 `src/platform/win32.rs`、`src/platform/wayland_layer.rs` 与 `src/renderer/mod.rs` 的 `new_raw` 相关 FFI 边界。只可维持、收窄或改为安全封装，改动边界前须说明原因并获用户确认，附 `// SAFETY:` 证明。
- 仓库公开，不提交密钥、Token、本机 `config.toml`、存档或 `target/`。临时文件放在 `/tmp/`，用后清理。

## 性能与验证

- 禁用 WebView、Electron、Tauri、tokio 和重型游戏引擎 ECS。用 `ControlFlow::WaitUntil` 休眠限帧，禁止空转及 `timeBeginPeriod(1)`。
- 优先 DX12 / Vulkan，避免无谓初始化 GL/EGL。保留独显 → 核显 → 虚拟 GPU → 软件渲染（WARP / llvmpipe）的自动选卡与故障降级。
- 粒子由 GPU 顶点着色器无状态实例化，禁止 CPU 逐粒子更新。贴图和 LUT 上传后立即释放 CPU 像素缓冲。输出到 sRGB 表面前将感知色值转为线性值（`pow(c, 2.2)`），避免重复转换。
- Linux 只检测 `type == "Battery"` 且 `scope != "Device"` 的系统电池。
- Cargo 命令串行执行，每次最多 2 个编译任务。Release 保持 `codegen-units = 1` 和 fat LTO，若内存不足可临时用 thin LTO 并告知用户。避免重型构建依赖和 `build.rs` 代码生成器。
- 功能改动后跑 `cargo test --offline`。渲染或着色器改动另用 `--snapshot /tmp/livedesk_check.ppm` 检查画面和平均 RGB，必要时验证 `--tier igpu` 和 `--tier cpu`。
