# 安装

从 [Apollo 的发布页](https://github.com/apollo-dev-tools/apollo-app/releases/latest)下载 zip：

| Zip | 适用于 |
|---|---|
| `apollo-app-<version>-macos-aarch64.zip` | Apple 芯片的 macOS |
| `apollo-app-<version>-windows-x86_64.zip` | x64 的 Windows |

没有适用于 Intel Mac 的构建。[Apollo 0.2.5](https://github.com/apollo-dev-tools/apollo-app/releases/tag/v0.2.5) 是最后一个能在 Intel Mac 上运行的版本。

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
把该文件夹加入 PATH 后，就能使用 `apollo-app` 命令。
升级时，先退出 Apollo，再替换整个 `apollo-app` 文件夹；直接解压覆盖会留下旧版本的文件。

如果你是用 `just install` 从源码安装的 Apollo，请在**设置 → 应用 → 安装的应用**中卸载。你的设置、mod 和 apollo-core 会保留。zip 不会注册卸载程序；请退出 Apollo，然后删除解压出的文件夹。之后 Windows 仍会记得 Apollo 用于通知的名称。它不起任何作用；下面的命令会删除它：

```powershell
reg delete "HKCU\Software\Classes\AppUserModelId\apollo.dev.tools.apollo" /f
```

### 没有 GPU 时

在没有 GPU 的机器上（虚拟机、远程桌面或 Microsoft Basic Render Driver），Apollo 会改用适合 CPU 的更省资源的绘制方式：

- 大约每秒 30 帧
- 路径图块带抗锯齿，但没有单独的 MSAA 步骤；阴影较简单
- 窗口不透明，不使用 `window_blur`（主题中透明的部分显示为黑色）
- 使用灰度文字且不增强对比度，而不用 ClearType，因为它的彩色边缘在远程桌面中会发糊

把 `GPUI_SOFTWARE_RENDER` 设为 `force`，在有 GPU 时也这样绘制；设为 `off` 则从不这样绘制。默认值 `auto` 根据显卡决定。

## apollo-core

Apollo 只在 [apollo-core](https://github.com/apollo-dev-tools/apollo-core) 中运行你的终端，不使用其他 core。它的命令是 `apollo-core`，简写为 `apc`。

- **还没有安装。** 点击 **Install it for me**。Apollo 会运行 apollo-core 自己的安装程序（来自 GitHub），并先显示这条命令。它安装到 `~/.local/bin`，在 Windows 上安装到 `%LOCALAPPDATA%\Programs\apollo-core`。使用 WSL 时，安装到你所用的发行版中。
- **安装在别处。** 点击 **I have it somewhere…**，然后选择该文件。
- **版本太旧。** 点击 **Update apollo-core**。你的终端会继续运行。

其他名为 `apc` 的程序不会被使用，也不会被替换。

Apollo 的设置保存在 `~/.config/apollo-app`。

## 从 0.2 版本或 herdr 迁移

v0.2.5 及之前的 Apollo 使用 herdr 的设置目录，并在 herdr-core 中运行终端。这个版本有自己的目录和自己的 core，与旧的并存，不改动它们的任何内容。

**设置。** 在第一次打开新的 Apollo 之前，把你的设置带过来一次：

```sh
apollo-app import ~/.config/herdr-app
```

- 它会复制你的设置、按键、主题、字体，以及你自己制作或修改过的布局和 mod。在 Windows 上，该目录是 `%USERPROFILE%\.config\herdr-app`。
- 它会在 mod 中替换 Apollo 改过的名称，例如它们导入的模块，以及运行命令处的命令名称，并列出它改过的文件和它不能确定的行。旧文件保持不变。
- 新目录必须为空。如果你已经打开过新的 Apollo，请先退出它，并把 `~/.config/apollo-app` 移到别处。
- 在 macOS 上，首次启动后才有这个命令。在此之前，请运行 `/Applications/Apollo.app/Contents/MacOS/Apollo import ~/.config/herdr-app`。

**正在运行的终端**继续在 herdr-core 中运行，新的 Apollo 不显示它们。请用旧应用查看，或在终端中使用 `hc ls` 和 `hc attach`。

**空间和标签页**不会迁移，因为它们的终端在另一个 core 中。请重新创建。

**其他机器**需要各重新添加一次。你的 SSH 设置保持不变。Apollo 会提出在那里安装 apollo-core，与已有的 core 并存。

**你写的 mod** 现在从 `"apollo"` 导入，`hc()` 改名为 `apc()`。

**在 Windows 上用 `just install` 安装的版本**会在你再次运行 `just install` 时从 `Programs\herdr-app` 移到 `Programs\apollo-app`，PATH 条目、快捷方式和“安装的应用”中的条目也一起移动。如果该文件夹中还有其他文件，则不会改动它。

## 更新

Apollo 从不自行下载或安装自己。在发布版本中，**Settings → Updates** 控制如何检查 GitHub 上的 Apollo 新版本和 apollo-core：

- `"auto"`（默认）和 `"notify"` 都会每小时检查一次并通知你。点击 Download 会打开 [Apollo 的发布页](https://github.com/apollo-dev-tools/apollo-app/releases)。
- `"off"` 只在你选择 **Check now** 时检查。在 `settings.json` 中设置 `"updates": "off"` 即可使用此模式。

`APOLLO_APP_NO_UPDATE=1` 会关闭应用内的检查和更新。在 macOS 上，从 Finder 和 Dock 启动的应用不会继承 shell 的环境变量。

apollo-core 需要单独更新：在 **Settings → Updates** 中更新，或通过它的包管理器更新。终端会在 core 中继续运行。
菜单和命令面板中的 What's New 会打开 GitHub 发布页。

[首页](Home-zh-CN) · [English](Install)
