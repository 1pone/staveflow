<img src="assets/icon.svg" width="112" alt="Staveflow 图标">

# Staveflow

[English](README.md) | 简体中文

能在终端、iOS 设备和浏览器里使用的钢琴谱：上面是滚动五线谱，中间是瀑布图，下面是 88 键钢琴，边看边出声。

![Staveflow 正在演奏肖邦 C 小调夜曲 Op. 48 No. 1 第 48 小节](docs/screenshot.png)

*肖邦 C 小调夜曲 Op. 48 No. 1，第 48 小节，iTerm2。*

- **读谱演奏**：内置 5 首乐曲，也可以导入 MIDI 和 MusicXML，谱面、瀑布、琴键与声音同步。
- **全屏读谱**：五线谱放大到整个屏幕，可以翻页，也可以滚动。接上 MIDI 键盘还能跟着你弹的走，自动翻页。
- **官方曲库**：搜索持续增加的免费乐谱，选中即可下载。
- **整理曲库**：可以搜索、建文件夹，也可以修改曲名、作曲和难度。
- **自由演奏**：用 MIDI 键盘或电脑键盘弹奏，弹什么显示什么。
- **可换音色**：自带立式钢琴，可以下载雅马哈 C5 或施坦威 B 三角钢琴，也可以导入自己的音色库。
- **单个程序**：基本音色、乐谱字体和内置乐曲都打包在内。

界面默认是英文。在曲库里按 `l` 可以切换中英文，选择会被记住；也可以用 `--lang zh` 或 `--lang en` 只指定这一次。

## 三种用法

| | 适合 | 开始使用 |
|---|---|---|
| **终端版** | Mac，在终端窗口里用 | [安装](#安装与运行) |
| **iOS 版** | 已越狱或能侧载的 iPhone、iPad，支持触摸和 MIDI 键盘 | [说明](ios/README.zh-CN.md) |
| **网页版** | 有新版浏览器的电脑、平板或手机 | [打开](https://1pone.github.io/staveflow/) · [说明](web/README.zh-CN.md) |

三个版本使用同一个引擎，功能也一致。本页下面介绍的是终端版。

| iOS 版 | 网页版 |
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
staveflow import *.mxl     # 导入到曲库（也可以导入 .sf2 音色）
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
| f | [全屏读谱](#全屏读谱) |
| Esc | 返回曲库 |

播放时也可以用 MIDI 键盘跟着弹，自己按下的键显示为绿色。

### 全屏读谱

在演奏界面按 `f`，五线谱会占满整个窗口，像印刷乐谱一样分行显示。有两种读法，按 `v` 切换，选择会被记住。

- **翻页**：游标逐行扫过整页，到最后一行末尾后翻到下一页。
- **滚动**：正在演奏的一行始终在同一高度，奏完后谱面向上移动一行。

| 按键 | 作用 |
|---|---|
| 空格 | 播放 / 暂停 |
| ← → 或 PgUp / PgDn | 翻页，或滚动一屏 |
| ↑ ↓ | 翻页，或滚动一行 |
| 回车 | 回到游标 |
| v | 切换翻页 / 滚动 |
| k | 打开 / 关闭跟谱 |
| [ ] | 缩小 / 放大谱面 |
| , . | 上 / 下一小节 |
| < > | 减速 / 加速 |
| f 或 Esc | 退出全屏 |

Home、`1`、`2`、`l`、`m`、`-`、`=` 的作用不变。播放时去看别处，谱面会停在你翻到的地方，按回车继续跟随。也可以用鼠标：点一个音符就从那里开始，点左右两侧翻页，拖动或滚动滚轮可以看别处。

**跟谱。** 接上 MIDI 键盘，按 `k` 打开。从游标处弹起，或者先点一下要弹的音符；之后游标一直跟着你，弹到一页的最后一个音就翻页，手不用离开琴键。黄色的荧光带指出下一个要弹的音，刚翻页时也会指在新的一页上。弹错的音按你实际弹的键标成红色，写在该弹的音旁边，等你重新弹到那里才擦掉；按 `k` 关掉跟谱会全部清掉。乐曲自己播放时不跟，暂停时才跟。只弹一只手也可以。弹错、漏音、反复练同一小节都没关系；往回弹或换个地方弹，再弹几个音就能找到你。要翻到别的页时，会先等到连着几个音都对得上；你自己翻到的页也不会被拉走。谱上有几处一模一样的音乐时，取最近的一处，不对就点一下音符。

需要能显示图片的终端，见[终端](#终端)。

### 自由演奏

没有自动播放，弹什么就显示什么。接上 MIDI 键盘会自动识别（支持力度、延音踏板、热插拔），
也可以用电脑键盘：`Z`–`M` 一排是低八度，`Q`–`]` 一排是高八度，黑键在它们的上一排。←→ 换八度，空格是延音，Tab 是节拍器。

### 曲库

曲库先列出文件夹，再列出没有放进文件夹的乐曲。

| 按键 | 作用 |
|---|---|
| 回车 | 打开乐曲或文件夹 |
| / | 搜索曲名、作曲和文件夹名 |
| e | 编辑乐曲：曲名、作曲、难度（1–5，0 表示没有）和所在文件夹；或给文件夹改名 |
| o | [官方曲库](#官方曲库) |
| n | 新建文件夹 |
| d | 删除乐曲或文件夹 |
| b | 恢复删掉的内置乐曲 |
| Esc | 退出搜索或文件夹 |

编辑不会改动乐谱文件。删除文件夹时，里面的乐曲会回到首页。文件夹和修改内容保存在 `scores` 旁边的 `library.tsv` 里。

### 官方曲库

在曲库里按 `o` 浏览[官方曲库](https://github.com/1pone/staveflow-scores)：都是允许任何人使用和分享的乐谱，按作曲家排列。直接输入就能搜索曲名、作曲家、作品集和俗称，中英文都可以，不分大小写和重音符号；作品号随便怎么写，`op9 no2` 和 `9 2` 都能找到 Op. 9 No. 2。

↑ ↓ 选择，回车下载。下载的乐曲放在与作曲家同名的文件夹里，再按回车就能打开。离开这一页会停止下载。选中乐谱的许可证和署名显示在下方。

上次的列表保存在 `scores` 旁边的 `official.tsv` 里，没有网络时也能浏览。下载需要 `curl`，macOS 自带。

### 导入

按 `i` 输入路径，或把文件直接拖进窗口。文件夹打开时，新导入的乐曲会放进这个文件夹。导入时会复制一份，
macOS 上存放在 `~/Library/Application Support/staveflow/scores/`（可用环境变量 `STAVEFLOW_HOME` 改位置）。

支持 `.mid` `.midi` `.musicxml` `.xml` `.mxl`。MuseScore 等软件都能导出这些格式。

### 钢琴音色

在曲库里按 `s` 选择音色。切换后会试听几个音，选择会被记住。

| 音色 | |
|---|---|
| 立式钢琴 | 自带 |
| 雅马哈 C5 三角钢琴 | 86 MB，第一次选用时下载；中断后再选一次会接着下载 |
| 施坦威 B 三角钢琴 | 68 MB，下载方式相同 |
| 自己的音色 | 512 MB 以内的 `.sf2` 音色库：按 `i` 导入，或把文件拖进窗口。不支持压缩的 `.sf3` |

所有音色都会调到同样的响度。下载和导入的音色存放在 `scores` 旁边的 `sounds` 文件夹里，在列表中按 `d` 可以删除。只想试用一次，可以加 `--soundfont 文件.sf2`。下载需要 `curl`，macOS 自带。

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
- MusicXML 里的连线、指法、装饰音、琶音、断奏和重音、延长号都会画出来。颤音、波音、回音、琶音、断奏、重音还会体现在声音里：巴赫、亨德尔、斯卡拉蒂、库普兰、拉莫、普赛尔、海顿、莫扎特的颤音从上方音开始，其余从写出的音开始。延长号只画，不停顿。
- MusicXML 里的力度、渐强渐弱的楔形，以及 *cresc.*、*dim.* 一类文字都会画出来，音量跟着它们变化。没写明渐强渐弱到哪一级时，大约变化一级。
- MusicXML 里的踏板记号和 *rit.*、*dolce*、*Lento* 一类文字都会画出来。踏板会体现在声音里；*rit.*、*accel.* 不会自动变速，除非文件里写明了速度。拉丁字母以外的文字（如中文）不画。
- 自由演奏的谱面只按时间摆放音符，不推断节奏时值。

## 开发

| 文件 | 内容 |
|---|---|
| `src/score.rs` | 乐谱模型、反复展开、临时记号、速度换算 |
| `src/import_xml.rs` `src/import_midi.rs` | 导入 |
| `src/engrave.rs` | 五线谱排版与绘制 |
| `src/sheet.rs` `src/reader.rs` | 全屏读谱：分行；翻页、滚动和游标 |
| `src/follow.rs` | 跟谱：从弹下的音找出弹到了哪里 |
| `src/keys.rs` | 键盘布局、瀑布、琴键 |
| `src/audio.rs` | 合成器与音序器（在音频回调里走时钟） |
| `src/library.rs` `src/shelf.rs` | 曲库：乐谱、文件夹、修改内容和搜索 |
| `src/official.rs` `src/fetch.rs` | 官方曲库：列表和搜索；终端版的下载 |
| `src/sounds.rs` `assets/sounds.tsv` | 钢琴音色：存放，以及可下载的列表 |
| `src/midi_in.rs` | MIDI 键盘 |
| `src/gfx.rs` | 终端图片输出 |
| `src/app.rs` | 界面与交互 |
| `src/lang.rs` | 界面语言（中英文） |

```bash
cargo test --release
cargo run --release --example snapshot -- 4 /tmp/nocturne 3 231   # 不开终端，导出谱面 PNG 和 WAV
```

iOS 版在 [`ios/`](ios/README.zh-CN.md#构建)，网页版在 [`web/`](web/README.zh-CN.md#构建)。它们使用同一份 Rust 代码，改动 `src/` 会影响三个版本。

### 发布新版本

修改 `Cargo.toml` 里的 `version`，在 `ios/core` 和 `web/core` 里也运行 `cargo update -p staveflow --offline`，提交后再推送对应的标签，例如 `v0.1.1`。GitHub Actions 会在两种架构的 Mac 上跑测试、编译，然后发布。iOS 安装包需要用 `ios/build.sh` 和 `packaging/ios/build-deb.sh` 手动构建。网页版的相关改动推送到 `main` 后会自动发布。

供下载的音色放在名为 `sounds-1` 的 Release 里，网页版的流水线会把它们复制到 `https://1pone.github.io/staveflow/sounds/`，三个版本都从那里下载。要增加音色，把文件传到这个 Release，再在 `assets/sounds.tsv` 里加一行；更新已有音色时要换文件名。两个文件都由 `tools/make-sounds.py` 从原始录音生成。设置 `STAVEFLOW_SOUNDS_URL` 可以改用别的下载地址。

官方曲库是另一个仓库 [staveflow-scores](https://github.com/1pone/staveflow-scores)，发布在 `https://1pone.github.io/staveflow-scores/`。那里增加乐谱后，不用更新 Staveflow 就能看到。设置 `STAVEFLOW_SCORES_URL` 可以改用别的地址；网页版在构建时读取它。

## 素材来源

- 音色：FreePats [Upright Piano KW](https://freepats.zenvoid.org/Piano/acoustic-grand-piano.html)，CC0。
- 雅马哈 C5（下载）：Alexander Holm 录制的 [Salamander Grand Piano](https://freepats.zenvoid.org/Piano/acoustic-grand-piano.html)，[CC BY 3.0](https://creativecommons.org/licenses/by/3.0/)。用 `tools/make-sounds.py` 做了修改：16 档力度取 5 档，采样缩短并加循环，各档响度对齐。
- 施坦威 B（下载）：Versilian Studios 的 [Versilian Community Sample Library](https://github.com/sgossner/VCSL) 中的 *Grand Piano, Steinway B*，[CC0 1.0](https://github.com/sgossner/VCSL/blob/master/LICENSE)。用同一个脚本做了修改：采样缩短并加循环，去掉低频噪声，各键、各档响度对齐。
- 乐谱字体：[Bravura](https://github.com/steinbergmedia/bravura)，SIL OFL 1.1。谱面上的文字：[Edwin](https://github.com/MuseScoreFonts/Edwin)，SIL OFL 1.1。
- 乐谱：《小星星》《欢乐颂》为本项目自行编写；《C 小调夜曲》Op.48 No.1 来自 [肖邦研究所初版乐谱库](https://github.com/pl-wnifc/humdrum-chopin-first-editions)
  （© The Fryderyk Chopin Institute，CC BY 4.0，在 [staveflow-scores](https://github.com/1pone/staveflow-scores/blob/main/scores/chopin/nocturnes/op-48-no-1.toml) 里转换并修正，每处改动都有记录，速度数值为近似值）；《G 大调小步舞曲》和 *The Entertainer* 取自 [musetrainer/library](https://github.com/musetrainer/library)，两份文件内都标明为公版。

## 许可证

代码采用 [MIT 许可证](LICENSE)。内置的音色、字体和乐谱沿用各自的许可，见[素材来源](#素材来源)。
