# livedesk · 《花影游塘》

Windows 和 Linux 上的手绘 2.5D 互动桌面。粉色花枝垂到池边，鸭群带着倒影穿过水面，锦鲤在浮叶下面游动。桌面没有常驻操作面板。

## 运行

从 [GitHub Releases](https://github.com/DDGRCF/livedesk/releases/latest) 下载对应的 x64 压缩包并解压。Windows 在 PowerShell 运行 `./livedesk.exe --preview`，Linux 在终端运行 `./livedesk --preview`。素材已内嵌。

也可以在准备好 Rust 和依赖缓存后从源码构建。

```bash
cargo build --release --offline
./target/release/livedesk --preview --hour 10
```

不带参数时尝试进入壁纸模式。Windows 使用 WorkerW，Linux 支持 X11 和提供 wlr-layer-shell 的 Wayland 桌面。无法嵌入时回退到窗口预览。桌面是否提供指针与点击事件取决于系统，预览窗口可以体验全部交互。

## 和花塘互动

- 两侧树木随风摇曳。拂过树枝会带动相连的枝梢，点击花枝会抖落花瓣。
- 移动指针掠过池水，鱼会转向避让。每只鸭子独自选路、转身、低头觅食，小鸭有时会跟着大鸭游。
- **按住一只鸭子约 0.7 秒**，它会拍水起飞。离开 5.5 到 11.5 秒后，从左岸或右岸悄悄探头，再游回来。短按只会惊动它，提前松开或拖开可取消起飞。
- **左键点击空水面投喂**，最多撒下三粒金色鱼食。锦鲤会转向追食，吃到后腹部变圆，再慢慢恢复。每条鱼前八次吃食都会增加体长和鳍宽，成长进度会保留。
- 点击右下方带露珠的浮叶照料睡莲。每日最多推进一次，依次长出绿苞、显色、开花，离开多日不会倒退。
- 按 `1` 至 `5` 切换时段，`0` 或 `R` 恢复系统时间，`T` 快进一天。快进只改变光照。
- `Space` 暂停或继续，`F` 切换风力，`M` 开关夜间萤火，`Esc` 或 `Q` 退出。

养成进度保存在用户配置目录 `livedesk/pond-v1.toml`，与 `config.toml` 分开。Linux 使用 `$XDG_CONFIG_HOME` 或 `~/.config`，Windows 使用 `%APPDATA%`。快照和自动演示使用临时场景，不读写花塘存档。

## 渲染与验证

窗口、壁纸和离屏导出使用同一套渲染流程。鸭群使用三维骨骼和手绘羽毛纹理，先渲染到透明图集，随后与水面倒影一起合成。底图不做动态扭曲。锦鲤由分段网格和胸鳍组成，花枝绕锚点摆动，水面用行进波计算光照。落花与萤火由 GPU 实例化。自动选卡按独显、核显、虚拟 GPU、软件渲染依次尝试。可用 `--tier igpu` 优先核显，或 `--tier cpu` 指定软件渲染。

```bash
cargo test --offline
./target/release/livedesk --snapshot /tmp/livedesk_check.ppm --hour 18.5
./target/release/livedesk --preview --tier igpu --frames 120
```

`--demo-interaction <目录>` 会导出 588 张 1280 × 720 的 PPM 和指针轨迹，约需 1.52 GiB 空间。默认帧率为 24 FPS，可用 `--demo-fps 48` 导出更流畅的版本，所需空间也会翻倍。请使用独立临时目录并在检查后清理。

[资源与绘制说明](assets/README.md) · [重构方案](docs/refactor.md) · [工程约束](docs/engineering.md)
