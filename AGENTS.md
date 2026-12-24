# livedesk 项目工程约束（AGENTS.md）

本文件约束所有在本仓库中开发、修改、构建和测试的开发者与 AI 代理。

---

## 1. Rust `unsafe` 禁止策略

- **默认严格禁止新增任何 `unsafe` 代码**：所有业务逻辑、配置、时间与风场计算、Shader 管理、测试及新模块必须做到零 `unsafe`。
- **禁止通过 `#[allow(unsafe_code)]` 或绕过 lint 偷渡 `unsafe`**。
- **现有仅存的底层 FFI 遗留点（冻结，严禁扩大范围）**：
  - `src/platform/win32.rs`：Win32 系统 API 调用（`WorkerW` 嵌入、全屏/电池/光标检测）。
  - `src/platform/wayland_layer.rs` 与 `src/renderer/mod.rs`（`new_raw`）：向 `wgpu` 传入 `zwlr_layer_shell_v1` 原始 Wayland 句柄（`create_surface_unsafe`）。
  - 以上 3 处只允许维持现状或进一步收窄/替换为安全封装；若确实需要改动其边界，必须先向用户说明原因并获得确认，且附上清晰的 `// SAFETY:` 证明注释。
- **新增纯安全模块时**：建议在模块顶部显式声明 `#![forbid(unsafe_code)]`。

---

## 2. 编译并发与内存限制（严禁开大量编译进程 / 爆内存）

- **限制并发编译进程数**：项目级 [`.cargo/config.toml`](.cargo/config.toml) 已设置 `[build] jobs = 2`。执行 `cargo build` / `cargo test` / `cargo check` 时**不得擅自提高 `-j` 并发数**（不要使用 `-j` 不带数字或大于 2 的值）。
- **控制 `rustc` / LLVM 内存峰值**：
  - `Release` 构建维持 `codegen-units = 1` + `lto = "fat"`（如在低内存机器上 LTO OOM，可临时改为 `lto = "thin"` 并告知用户）。
  - 避免并行启动多个 `cargo` 进程（例如不要同时跑 `cargo check` + `cargo test` + `cargo build`）。
- **在内存受限环境下的推荐命令**：
  ```bash
  # 严格限制并发为 1~2，并通过 systemd cgroup 限制编译总内存（示例 2G）
  CARGO_BUILD_JOBS=2 systemd-run --user --scope -p MemoryMax=2G -- cargo build --release --offline
  CARGO_BUILD_JOBS=1 systemd-run --user --scope -p MemoryMax=1500M -- cargo test --offline
  ```
- **不要为了加速编译随意引入重型构建依赖或 `build.rs` 代码生成器**。

---

## 3. 运行时极低开销硬性约束

- **零重型依赖**：禁止引入 WebView / Electron / Tauri、`tokio` 异步运行时或重型游戏引擎 ECS。
- **绝不空转**：事件循环必须使用 `ControlFlow::WaitUntil` 休眠限帧；**禁止调用 `timeBeginPeriod(1)`**（避免阻止 CPU 深休眠）。
- **三级渲染自动降级**：必须保留 `独显 → 核显 → 虚拟 GPU → 软件渲染（Windows DX12 WARP / Linux Vulkan llvmpipe）` 自动选卡与故障降级逻辑；优先探测主后端（DX12 / Vulkan），避免无谓初始化 GL/EGL。
- **零 CPU 粒子循环与内存及时释放**：粒子动画保持在 GPU 顶点着色器无状态实例化；任何贴图/LUT 上传 GPU 后立即释放 CPU 像素缓冲。
- **色彩空间一致性**：渲染目标为 sRGB 表面时，所有感知 sRGB 色值必须在输出前转至线性空间（`pow(c, 2.2)`），避免双重 Gamma 导致夜晚发亮。
- **Linux 电池检测**：仅检查系统电池（`type == "Battery"` 且 `scope != "Device"`），避免无线鼠标/键盘等外设电池误触发降帧。

---

## 4. 开发与仓库规范

- 使用**中文**撰写沟通说明与关键注释。
- 临时测试文件（如 `--snapshot` 输出的 `.ppm`）统一放在 `/tmp/` 下，测试完成后清理，不得写入仓库目录或用户 `home` 目录。
- 本仓库为 **公开（PUBLIC）仓库**：严禁提交密钥、Token、本机 `config.toml` 或 `target/` 构建产物。
- 每次功能改动完成后，按低并发跑通：
  - `cargo test --offline`
  - 若改动渲染/着色器：运行 `--snapshot /tmp/livedesk_check.ppm` 检查渲染与色彩均值（可配合 `--tier igpu` / `--tier cpu` 验证降级档位）。
