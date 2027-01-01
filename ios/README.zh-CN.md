# Staveflow iOS 版

[English](README.md) | 简体中文

把 [Staveflow](../README.zh-CN.md) 的滚动五线谱、瀑布图和 88 键钢琴做成了原生应用，用手指操作。iPhone 和 iPad 都能用，需要 iOS 15 或更高版本。

![iOS 版在 iPad 上播放 The Entertainer，左手已静音并设了循环](../docs/ipad.png)

## 安装

应用没有上架 App Store。请在 [Releases](https://github.com/1pone/staveflow/releases) 下载对应的文件，或者[自己构建](#构建)。

| 你的设备 | 文件 | 安装方法 |
|---|---|---|
| 无根越狱，例如 Dopamine | `staveflow-app_<版本>_rootless.deb` | `sudo dpkg -i <文件>` |
| 隐根（roothide）越狱，例如 Relaxin | `staveflow-app_<版本>_roothide.deb` | `sudo dpkg -i <文件>` |
| TrollStore，或会重新签名的侧载工具 | `Staveflow_<版本>.ipa` | 用该工具打开 |

不确定用哪个 .deb，就运行 `dpkg --print-architecture`：`iphoneos-arm64` 是无根，`iphoneos-arm64e` 是隐根。

目前只在 iOS 17.5 模拟器里测试过，还没有在真机上测试。

## 使用

**曲库**：点一首曲子就能打开。“导入”支持 `.mid`、`.midi`、`.musicxml`、`.xml`、`.mxl`，也可以从别的应用把文件发送给 Staveflow。点 *English* / *中文* 切换语言。

**搜索、文件夹和编辑**：搜索框会查找曲名、作曲和文件夹名。点“新建文件夹”可以建文件夹，文件夹打开时导入的乐谱会放进去。左滑或长按乐曲，可以删除它，或修改曲名、作曲、难度和所在文件夹；文件夹也可以这样改名或删除，删除后里面的乐曲会回到首页。删掉的内置乐曲可以在列表末尾恢复。

**官方曲库**：点“官方曲库”（书本图标）可以浏览和搜索持续增加的免费乐谱。点一首就会下载，再点一次打开；它会放在与作曲家同名的文件夹里。搜索支持中英文、俗称和 `op9 no2` 这样的作品号。许可证和署名写在每首曲名下面。[更多说明](../README.zh-CN.md#官方曲库)

**钢琴音色**：在曲库里点“音色”（♪）。立式钢琴是自带的，雅马哈 C5（86 MB）和施坦威 B（68 MB）三角钢琴在选用时下载，也可以导入自己的 `.sf2` 音色库。选择会被记住，点垃圾桶可以删除并腾出空间。

**读谱演奏**

| 想做什么 | 怎么做 |
|---|---|
| 播放 / 暂停 | 点谱面或瀑布，或者点 ▶ |
| 前后移动 | 拖动谱面、瀑布或进度条；点小节号可以跳到指定小节 |
| 让瀑布显示更长或更短的时间 | 双指捏合 |
| 单手练习 | 点“左手”或“右手”让它静音，自己来弹 |
| 循环一段 | 在起点点一次循环按钮，终点再点一次，第三次取消 |
| 速度恢复 100% | 点百分比数字 |
| 给谱面留更多空间 | 点时间旁边的箭头收起播放条。瀑布上会留一个播放按钮，点旁边的箭头可以重新展开 |

屏幕上的琴键随时可以弹，自己弹的音显示为绿色。

**自由演奏**：可以多指弹屏幕上的琴键，也可以用 MIDI 键盘或电脑键盘，谱面和瀑布会显示你弹的内容。

![自由演奏，琴键上标着对应的电脑键盘字母](../docs/ipad-free-play.png)

**MIDI 键盘**：接上就会自动识别，支持力度和延音踏板。

**外接电脑键盘**：[按键与终端版相同](../README.zh-CN.md#使用)，只是没有 `g` 和 `b`。自由演奏时，↑ ↓ 调音量，PgUp / PgDn 调拍速，退格键清空音符。

## 注意

- 切到后台或锁屏后会停止播放。
- 用 .deb 安装时，与命令行版共用一个曲库：在一边删除，另一边也会消失，文件夹和修改内容也是共用的。乐谱存放在 `~/Library/Application Support/staveflow`，隐根越狱时位于越狱根目录内。
- 用 .ipa 安装时，乐谱在应用的“文稿”文件夹里，可以在“文件”应用中看到。
- 谱面本身的[限制](../README.zh-CN.md#已知限制)与终端版相同。

## 构建

```bash
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
ios/build.sh        # 还需要 Xcode、xcodegen 和 dpkg-deb
```

上面三个文件会生成在 `ios/build`，模拟器版在 `ios/build/products/Release-iphonesimulator/Staveflow.app`（用 `xcrun simctl install booted <路径>` 安装）。

`ios/build.sh test <模拟器 id>` 运行 Swift 测试，要用 iPad 模拟器，因为手机上有些按钮收在“更多”里；在 `ios/core` 里运行 `cargo test` 测试 C 接口。

代码结构和调试参数见[英文说明](README.md#how-it-works)。
