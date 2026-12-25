# 安装

从 [Apollo 的发布页](https://github.com/ForYouzi/apollo-app/releases/latest)下载 zip：

| Zip | 适用于 |
|---|---|
| `apollo-app-<version>-macos-aarch64.zip` | Apple 芯片的 macOS |
| `apollo-app-<version>-macos-x86_64.zip` | Intel 的 macOS |
| `apollo-app-<version>-windows-x86_64.zip` | x64 的 Windows |

每个版本还附有 `SHA256SUMS`，用来核对下载的文件。

## macOS

解压后把 `Apollo.app` 移到“应用程序”。
发布说明会写明 macOS 构建的签名方式。
用 Developer ID 签名并经过公证的构建，打开方式和普通应用一样。
临时（ad-hoc）签名的构建在首次启动时会被拦截：
右键点击 Apollo 并选择“打开”，或者清除一次隔离标记：

```sh
xattr -dr com.apple.quarantine /Applications/Apollo.app
```

## Windows

把 `apollo-app` 文件夹解压到任意位置；`apollo-app.exe` 用来打开应用。
把该文件夹加入 PATH 后，就能使用 `apollo-app` 命令。在 Windows 上命令名是 `apollo-app`：文档里写 `herdr-app` 的地方都改用它。
升级时，先退出 Apollo，再替换整个 `apollo-app` 文件夹；直接解压覆盖会留下旧版本的文件，例如 `herdr-app.exe`。

如果你是用 `just install` 从源码安装的 Apollo，请在**设置 → 应用 → 安装的应用**中卸载。你的设置、mod 和 herdr-core 会保留。zip 不会注册卸载程序；请退出 Apollo，然后删除解压出的文件夹。

### 没有 GPU 时

在没有 GPU 的机器上（虚拟机、远程桌面或 Microsoft Basic Render Driver），Apollo 会改用适合 CPU 的更省资源的绘制方式：

- 大约每秒 30 帧
- 路径图块带抗锯齿，但没有单独的 MSAA 步骤；阴影较简单
- 窗口不透明，不使用 `window_blur`（主题中透明的部分显示为黑色）
- 使用灰度文字且不增强对比度，而不用 ClearType，因为它的彩色边缘在远程桌面中会发糊

把 `GPUI_SOFTWARE_RENDER` 设为 `force`，在有 GPU 时也这样绘制；设为 `off` 则从不这样绘制。默认值 `auto` 根据显卡决定。

## herdr-core

Apollo 在 [herdr-core](https://github.com/herdrdev/herdr-core) 中运行你的终端。缺少 herdr-core 时 Apollo 会安装它，也可以更新无法使用的 herdr-core。

Apollo 与 Herdr 共用设置目录 `~/.config/herdr-app` 和同一个 core，因此会原样使用你的 Herdr 配置。命令仍然是 `herdr-app`（Windows 上是 `apollo-app`）。

## 更新

Apollo 从不自行下载或安装自己。在发布版本中，**Settings → Updates** 控制如何检查 GitHub 上的 Apollo 新版本和 herdr-core：

- `"auto"`（默认）和 `"notify"` 都会每小时检查一次并通知你。点击 Download 会打开 [Apollo 的发布页](https://github.com/ForYouzi/apollo-app/releases)。
- `"off"` 只在你选择 **Check now** 时检查。在 `settings.json` 中设置 `"updates": "off"` 即可使用此模式。

`HERDR_APP_NO_UPDATE=1` 会关闭应用内的检查和更新。在 macOS 上，从 Finder 和 Dock 启动的应用不会继承 shell 的环境变量。

herdr-core 需要单独更新：在 **Settings → Updates** 中更新，或通过它的包管理器更新。终端会在 core 中继续运行。
菜单和命令面板中的 What's New 会打开 GitHub 发布页。

[首页](Home-zh-CN) · [English](Install)
