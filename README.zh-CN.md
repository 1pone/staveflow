# Staveflow

[English](README.md) | 简体中文

能在终端、iPad 和浏览器里使用的钢琴谱：上面是滚动五线谱，中间是瀑布图，下面是 88 键钢琴，边看边出声。

![Staveflow 正在演奏肖邦 C 小调夜曲 Op. 48 No. 1 第 48 小节](docs/screenshot.png)

*肖邦 C 小调夜曲 Op. 48 No. 1，第 48 小节，iTerm2。*

- **读谱演奏**：内置 5 首乐曲，也可以导入 MIDI 和 MusicXML，谱面、瀑布、琴键与声音同步。
- **自由演奏**：用 MIDI 键盘或电脑键盘弹奏，弹什么显示什么。
- **单个程序**：音色、乐谱字体和内置乐曲都打包在内。

界面默认是英文。在曲库里按 `l` 可以切换中英文，选择会被记住；也可以用 `--lang zh` 或 `--lang en` 只指定这一次。

## 三种用法

| | 适合 | 开始使用 |
|---|---|---|
| **终端版** | Mac，在终端窗口里用 | [安装](#安装与运行) |
| **iPad 版** | 已越狱或能侧载的 iPad、iPhone，支持触摸和 MIDI 键盘 | [说明](ios/README.zh-CN.md) |
| **网页版** | 有新版浏览器的电脑、平板或手机 | [打开](https://1pone.github.io/staveflow/) · [说明](web/README.zh-CN.md) |

三个版本使用同一个引擎，功能也一致。本页下面介绍的是终端版。

| iPad 版 | 网页版 |
|---|---|
| [![iPad 上的 Staveflow](docs/ipad.png)](ios/README.zh-CN.md) | [![浏览器里的 Staveflow](docs/web.png)](web/README.zh-CN.md) |

## 安装与运行

macOS 11 及以上，Apple 芯片和 Intel 都可以：

```bash
curl -LsSf https://github.com/1pone/staveflow/releases/latest/download/staveflow-installer.sh | sh
```

这会把编译好的程序下载到 `~/.local/bin`，不需要安装 Rust；再运行一次就是更新。也可以在 [Releases](https://github.com/1pone/staveflow/releases) 页面手动下载。

也可以从源码编译，需要 [Rust](https://rustup.rs) 1.89 以上。Linux 和 Windows 尚未测试。

```bash
cargo install --git https://github.com/1pone/staveflow --locked
```

然后运行：

```bash
staveflow                  # 打开曲库
staveflow 曲子.mid         # 直接演奏一个文件
staveflow free             # 直接进入自由演奏
staveflow import *.mxl     # 导入到曲库
```

## 使用

### 读谱演奏

右手蓝色，左手橙色。

| 按键 | 作用 |
|---|---|
| 空格 | 播放 / 暂停 |
| ← → | 上 / 下一小节（PgUp / PgDn 跳 8 小节，Home 回开头） |
| ↑ ↓ | 速度 20%–200%，不变调 |
| 1 / 2 | 静音右手 / 左手，自己弹那一只手 |
| l | 循环：第一次定起点，第二次定终点，第三次取消 |
| m | 节拍器 |
| [ ] | 瀑布显示更长 / 更短的时间 |
| - = | 音量 |
| g | 切换图片 / 字符显示（谱面和瀑布） |
| Esc | 返回曲库 |

播放时也可以用 MIDI 键盘跟着弹，自己按下的键显示为绿色。

### 自由演奏

没有自动播放，弹什么就显示什么。接上 MIDI 键盘会自动识别（支持力度、延音踏板、热插拔），
也可以用电脑键盘：`Z`–`M` 一排是低八度，`Q`–`]` 一排是高八度，黑键在它们的上一排。←→ 换八度，空格是延音，Tab 是节拍器。

### 曲库与导入

按 `i` 输入路径，或把文件直接拖进窗口。导入时会复制一份，
macOS 上存放在 `~/Library/Application Support/staveflow/scores/`（可用环境变量 `STAVEFLOW_HOME` 改位置）。

支持 `.mid` `.midi` `.musicxml` `.xml` `.mxl`。MuseScore 等软件都能导出这些格式。

## 终端

- **图片显示**（谱面和瀑布）需要 Kitty 图片协议：iTerm2 3.6+、Kitty、Ghostty、WezTerm。启动时自动检测，不支持时（包括 tmux 里）改用字符绘制。
- 宽度 104 列以上可显示完整 88 键，最小 60×20。
- 电脑键盘弹奏时请切到英文输入法。

### 提示“当前终端不支持图片显示”

程序仍可正常使用，只是谱面改用字符绘制。想知道原因，在同一个窗口里运行：

```bash
echo "$TERM_PROGRAM $TERM_PROGRAM_VERSION | tmux=$TMUX | ssh=$SSH_CONNECTION"
```

| 输出 | 原因 | 解决办法 |
|---|---|---|
| `Apple_Terminal` | macOS 自带的“终端”不支持这种图片 | 换用上面列出的终端，例如 `brew install --cask iterm2` |
| `iTerm.app`，版本低于 3.6 | iTerm2 版本太旧 | 升级 iTerm2 |
| `vscode` | 在编辑器的内置终端里运行 | 换到独立的终端窗口 |
| `tmux=` 后面有内容 | tmux 会拦住图片 | 退出 tmux 再运行 |
| `ssh=` 后面有内容 | 连接可能太慢，检测只等 0.6 秒 | 在本机运行，或按下面的方法强制开启 |

如果终端支持图片却没有检测出来，运行 `staveflow --graphics image`。这时如果看不到谱面，按 `g` 切回字符显示。

## 已知限制

- MIDI 文件只有演奏数据，五线谱是推算出来的：每只手写成一个声部，单轨文件按音区猜左右手。想要准确的谱面，请用 MusicXML。
- 不画圆滑线、力度文字、指法和装饰音记号；力度、踏板会体现在声音里。
- 自由演奏的谱面只按时间摆放音符，不推断节奏时值。

## 开发

| 文件 | 内容 |
|---|---|
| `src/score.rs` | 乐谱模型、反复展开、临时记号、速度换算 |
| `src/import_xml.rs` `src/import_midi.rs` | 导入 |
| `src/engrave.rs` | 五线谱排版与绘制 |
| `src/keys.rs` | 键盘布局、瀑布、琴键 |
| `src/audio.rs` | 合成器与音序器（在音频回调里走时钟） |
| `src/midi_in.rs` | MIDI 键盘 |
| `src/gfx.rs` | 终端图片输出 |
| `src/app.rs` | 界面与交互 |
| `src/lang.rs` | 界面语言（中英文） |

```bash
cargo test --release
cargo run --release --example snapshot -- 4 /tmp/nocturne 3 231   # 不开终端，导出谱面 PNG 和 WAV
```

iPad 版在 [`ios/`](ios/README.zh-CN.md#构建)，网页版在 [`web/`](web/README.zh-CN.md#构建)。它们使用同一份 Rust 代码，改动 `src/` 会影响三个版本。

### 发布新版本

修改 `Cargo.toml` 里的 `version`，在 `ios/core` 和 `web/core` 里也运行 `cargo update -p staveflow --offline`，提交后再推送对应的标签，例如 `v0.1.1`。GitHub Actions 会在两种架构的 Mac 上跑测试、编译，然后发布。iPad 安装包需要用 `ios/build.sh` 和 `packaging/ios/build-deb.sh` 手动构建。网页版的相关改动推送到 `main` 后会自动发布。

## 素材来源

- 音色：FreePats [Upright Piano KW](https://freepats.zenvoid.org/Piano/acoustic-grand-piano.html)，CC0。
- 乐谱字体：[Bravura](https://github.com/steinbergmedia/bravura)，SIL OFL 1.1。
- 乐谱：《小星星》《欢乐颂》为本项目自行编写；《C 小调夜曲》Op.48 No.1 来自 [肖邦研究所初版乐谱库](https://github.com/pl-wnifc/humdrum-chopin-first-editions)
  （© The Fryderyk Chopin Institute，CC BY 4.0，由 `tools/krn2mxl.py` 转换并修正，速度数值为近似值）；《G 大调小步舞曲》和 *The Entertainer* 取自 [musetrainer/library](https://github.com/musetrainer/library)，两份文件内都标明为公版。

## 许可证

代码采用 [MIT 许可证](LICENSE)。内置的音色、字体和乐谱沿用各自的许可，见[素材来源](#素材来源)。
