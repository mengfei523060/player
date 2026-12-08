# player — 跨平台终端音乐播放器

`player.py` 的 Rust 重构版，使用 **rodio + symphonia + cpal** 实现真正的三平台支持，
不再依赖 macOS 专有的 `afplay`/`afinfo`/`SIGSTOP`。

## 平台与后端

| 平台 | 音频输出 (cpal) | 备注 |
|------|----------------|------|
| macOS | CoreAudio | arm64 / x86_64 原生构建 |
| Linux | ALSA | 构建需 `libasound2-dev` |
| Windows | WASAPI | MSVC 工具链 |

解码统一由 **symphonia 0.5** 完成（按文件内容嗅探格式，与扩展名无关）：

| 格式 | 扩展名 | 说明 |
|------|--------|------|
| MP3 | `.mp3` | |
| AAC / ALAC | `.m4a` | ALAC 经 `symphonia-alac` |
| WAV / PCM | `.wav` | |
| AIFF | `.aiff` `.aif` | 经 `symphonia-aiff` |
| AAC 裸流 | `.aac` | |
| FLAC | `.flac` | |
| Ogg Vorbis | `.ogg` | |

## 构建

```bash
# 本机（三平台命令相同）
cargo build --release
# 产物: target/release/player（Windows 为 player.exe）
```

Linux 需先安装 ALSA 头文件：

```bash
sudo apt-get install -y libasound2-dev   # Debian/Ubuntu
```

### CI 三平台构建

`.github/workflows/player-build.yml` 在 push/PR（涉及 `player/**`）时自动构建
4 个产物：`player-macos-arm64`、`player-macos-x86_64`、`player-linux-x86_64`、
`player-windows-x86_64`，并在每个平台跑单元测试。

### 本地交叉编译（可选）

macOS 上可用 [cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild) 交叉编译：

```bash
cargo install cargo-zigbuild && brew install zig
cargo zigbuild --release --target x86_64-unknown-linux-gnu   # 需 zig
cargo zigbuild --release --target x86_64-pc-windows-gnullvm  # 需 zig + llvm
```

## 使用

```bash
player                # 扫描当前目录
player ~/Music        # 扫描目录（第一层，按文件名排序）
player a.mp3 b.m4a    # 指定文件/目录混合，自动开播第一首
```

按键（与原版一致）：

| 按键 | 功能 |
|------|------|
| `↑`/`↓` 或 `j`/`k` | 选择曲目 |
| `Enter` | 播放选中曲目 |
| `空格` | 暂停 / 继续 |
| `n` / `p` | 下一首 / 上一首 |
| `q` | 退出 |

曲目播完自动播放下一首，最后一首播完回到"未在播放"。

## 实现要点

- **音频设备**：`DeviceSinkBuilder::open_default_sink()` 打开默认设备并保持
  `MixerDeviceSink` 存活（它拥有音频流，drop 即停止输出）。
- **每曲一个新 `rodio::Player`**：`Player::connect_new(&sink.mixer())`。
  旧 Player 被 drop 时置内部 stopped 标志，音频线程 ~5ms 内停掉当前源。
  这样避免了 `Player::append()` 在 stopped 状态下阻塞 UI 线程（rodio 0.23 新 API 的陷阱）。
- **进度条**：手动计时（`started`/`paused_total`/`paused_at`），总时长取
  `Decoder::total_duration()`（symphonia 解析，替代原版的 `afinfo` 子进程）。
  时长未知的格式（如部分流式文件）进度条退化为仅显示已播时间。
- **暂停/继续**：`Player::pause()`/`play()`（替代原版的 SIGSTOP/SIGCONT，Windows 上原本不可用）。
- **自动切歌**：主循环以 200ms 轮询 `Player::empty()`。`append()` 同步递增内部
  sound_count、播完由 `Done` 包装器递减，因此轮询是安全的结束检测。
- **坏文件**：打开/解码失败时打印到 stderr 并停在该曲（不静默跳过）。

## 与 Python 原版 (player.py) 的差异

1. **自动开播条件**：原版为 `len(sys.argv) > 2`（需 ≥2 个参数才自动开播，与其
   文档注释矛盾，疑为笔误）；本版按文档意图实现为 **≥1 个显式路径参数即自动开播**。
2. **时长来源**：`afinfo` 子进程 → symphonia `total_duration()`（跨平台）。
3. **暂停实现**：SIGSTOP/SIGCONT（仅类 Unix）→ rodio `pause()`/`play()`（三平台）。
4. **界面**：curses → ratatui + crossterm（Windows 终端可用）。
5. 播放列表收集、按键表、`MM:SS` 格式、进度条宽度(24)、截断行为均与原版一致。

## 测试

```bash
cargo test
```

单元测试不依赖音频设备与 TTY（含 WAV 解码 + 时长解析的无头测试），可在 CI 运行。
出声效果需在有音频设备的真实机器上验证。

## 许可

- rodio: MIT OR Apache-2.0 · cpal: Apache-2.0 · symphonia: **MPL-2.0**
  （symphonia 为文件级弱 copyleft：作为库链接使用不传染本项目代码，
  分发时保留 symphonia 源文件的 MPL 声明即可。）