# Staveflow 网页版

[English](README.md) | 简体中文

在浏览器里使用 [Staveflow](../README.zh-CN.md)：滚动五线谱、瀑布图和 88 键钢琴，界面与 [iPad 版](../ios/README.zh-CN.md)一致，电脑、平板、手机都能用。不用安装，导入的乐谱只留在你的设备上。

**打开：<https://1pone.github.io/staveflow/>**

![网页版里的肖邦 C 小调夜曲](../docs/web.png)

## 浏览器

| 浏览器 | 能否使用 | MIDI 键盘 |
|---|---|---|
| Chrome、Edge 94 及以上 | 可以；已在 Mac 的 Chrome 上测试 | 支持 |
| Safari 15.4 及以上 | 可以；只在 iOS 17.5 模拟器里测试过 | Safari 不支持 |
| Firefox 100 及以上 | 应该可以，未测试 | 未测试 |

iPad 和 iPhone 上的所有浏览器都不能连接 MIDI 键盘，需要的话请用 [iPad 版](../ios/README.zh-CN.md)。

## 使用

第一次打开要下载钢琴音色（压缩后约 7 MB），之后离线也能用。

**曲库**：点一首曲子就能打开。点“导入乐谱”或把文件拖进窗口即可导入，支持 `.mid`、`.midi`、`.musicxml`、`.xml`、`.mxl`。点 *English* / *中文* 切换语言。

**读谱演奏**

| 想做什么 | 怎么做 |
|---|---|
| 播放 / 暂停 | 点谱面或瀑布，或者点 ▶ |
| 前后移动 | 拖动谱面、瀑布或进度条；点小节号可以跳到指定小节 |
| 让瀑布显示更长或更短的时间 | 双指捏合，或按住 Ctrl 滚动鼠标滚轮 |
| 单手练习 | 点“左手”或“右手”让它静音，自己来弹 |
| 循环一段 | 在起点点一次循环按钮，终点再点一次，第三次取消 |
| 速度恢复 100% | 点百分比数字 |

**自由演奏**：可以用鼠标、手指、电脑键盘或 MIDI 键盘弹。使用 MIDI 键盘时，先点“连接 MIDI 键盘”并允许访问，支持力度和延音踏板。

**快捷键**：[与终端版相同](../README.zh-CN.md#使用)，只是没有 `g`。自由演奏时，↑ ↓ 调音量，PgUp / PgDn 调拍速，退格键清空音符。

## 注意

- 切换到别的标签页或锁屏后会暂停播放。
- 导入的乐谱只保存在当前浏览器里。Safari 如果一周没有打开这个网站，可能会把它们清掉；添加到主屏幕可以避免。
- 用蓝牙耳机时，画面可能比声音早，因为不是所有浏览器都会报告延迟。
- `.mxl` 文件必须使用常见的压缩方式（deflate 或不压缩）。

## 构建

```bash
rustup target add wasm32-unknown-unknown
cd web
npm install
npm run dev        # 开发，修改 TypeScript 后自动刷新
npm run build      # 正式版，生成到 web/dist
npm run preview    # 在 http://127.0.0.1:4173 打开正式版
```

需要 Rust 1.89 和 Node 20 或更高版本。修改 Rust 代码后运行 `npm run core`。

`dist` 是纯静态文件，放到任意网站的任意目录都能用，不需要特殊响应头，但不能直接双击打开。除了 `localhost`，网站必须使用 https。

测试方法和代码结构见[英文说明](README.md#tests)。
