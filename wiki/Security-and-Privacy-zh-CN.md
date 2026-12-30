# 安全与隐私

## Mod 拥有你的权限

Mod 是在 Apollo 内运行的受信任 JavaScript。它可以用你的环境运行程序、访问网址和读取文件。
`fs/promises` 模块只能写入应用目录，但 `writeTextFile` 和 mod 运行的任何程序都可以写到别处。这不是安全边界。
Mod 还可以在已连接的机器上运行程序。

不会对每个程序或网络请求弹出权限提示。安装 mod 之前先读一遍，把它当作你会亲自运行的 shell 脚本来对待。
布局可以加载 mod。也要检查其中的引用。

## 来自 GitHub 的 mod

`apollo-app mod install` 用 `git` 获取仓库，并且只在你运行它时进行。它会显示代码中提到的能力，例如运行程序或使用网络。Mod 可以隐藏这些，所以该列表不是证明：请阅读代码。
在你同意之后，一次检查会加载该 mod，期间没有程序、网络或写入权限。安装后的 mod 与你自己的 mod 拥有相同的权限。
应用目录中的 `github-mods.json` 记录仓库、提交和每个文件的指纹。

## 项目 mod

本地 Git 仓库可以在主检出目录的 `.apollo/mods/<name>/` 中提供视图，在关联的工作树中工作时也一样。接受之前请先检查全部内容。它们拥有与你自己的 mod 相同的权限。
远程和 WSL 终端不提供项目 mod。

- **接受之前：** Apollo 最多读取 1,024 个条目、16 层目录和 16 MiB，拒绝链接，并记录文件的 SHA-256 哈希。仓库中的任何内容都不会运行。
- **接受时：** Apollo 把这些文件复制到应用目录的 `mods/.projects/`。只有副本会运行。其中的链接处理器不启用。
- **文件更改时：** Apollo 会再次询问，删除文件时也一样。**Not now** 会保留你接受的版本。
- **切换到其他项目时：** 它的命令面板条目和浮动视图会隐藏。隐藏的视图保留状态，并且仍可运行代码。

应用目录中的 `project-mods.json` 记录检出路径、你接受的内容、已安装的名称和哈希，以及你上次拒绝的版本。你编辑过的副本在被替换时会保留在磁盘上。

## 哪些内容留在磁盘上

默认的应用目录是 `~/.config/apollo-app`，在 macOS 和 Windows 上也一样（在你的用户目录下）。
`XDG_CONFIG_HOME` 更改配置根目录。`APOLLO_APP_HOME` 直接指定应用目录，并且优先。

该文件夹存放你的设置、按键、布局、mod、生成的智能体指南和 API 类型。
它还存放 mod 数据、共享状态、窗口位置、本屏幕的焦点和缩放，以及上次运行的版本。
Mod 可能在这里存放敏感数据。Apollo 不会加密该文件夹。
[已安装指南的文件一览](https://github.com/apollo-dev-tools/apollo-app/blob/main/defaults/AGENTS.md#the-files)说明了各个文件。

应用的[日志](Usage-zh-CN#日志)也在这里。它从不包含你输入的内容、程序的输出或服务器给出的信息。

空间、标签页和拆分保存在每台机器的 core 文档中，不在应用目录里。
终端及其输出属于 [apollo-core](https://github.com/apollo-dev-tools/apollo-core)。
删除应用目录不会停止 core，也不会清除它的数据。

应用在其目录中提供一个本地控制套接字，供智能体查看和操作窗口。
能访问该目录，就等于能访问窗口及其命令。
远程连接通过 core 使用 SSH。

## 其他机器的密码

只有在 SSH 等待输入时，Apollo 才会询问密码、密钥口令、PIN 或验证码。你的回答会交给你电脑上一个隐藏终端里的 SSH。Apollo 不会保存它、记录它，也不会把它放到命令行上。

远程机器不能冒充你的电脑。只有当问题周围没有来自那台机器的文字时，Apollo 才会询问密钥口令，或询问是否信任新机器。其他问题都留在终端里，由你阅读和回答。

如果某台机器的身份发生了变化，Apollo 不会连接，也不提供接受它的按钮。
SSH 会在登录最后一次使用后保持 10 分钟。把密钥放进 SSH agent 可以避免再次输入密码。

## 更新与签名

无论是发布版本还是源码构建，Apollo 都从不更新自己。请从 [Apollo 的发布页](https://github.com/apollo-dev-tools/apollo-app/releases)下载新版本；每个版本都在 `SHA256SUMS` 中列出 SHA-256 校验和。
与下载文件一起发布的校验和能发现文件损坏，但它不是独立的签名。

发布版本会检查 GitHub 上有没有更新的 Apollo 版本。共用的 `updates` 模式 `"auto"` 和 `"notify"` 都会每小时检查一次，并且只通知你。`"off"` 仍可手动检查。`APOLLO_APP_NO_UPDATE=1` 会关闭应用内的检查和更新，包括 apollo-core 的更新。在 macOS 上，从 Finder 和 Dock 启动的应用不会继承 shell 的环境变量；请在 `settings.json` 中使用 `"updates": "off"` 关闭后台检查。

apollo-core 单独更新。发布版本会读取[其最新发布](https://github.com/apollo-dev-tools/apollo-core/releases/latest)的清单，检查有没有同一代的更新版本，由 Settings → Updates 使用 core 自己的更新程序（`apc update`）安装。由包管理器管理的 core 交给该包管理器更新。

[发布说明](https://github.com/apollo-dev-tools/apollo-app/releases)会写明 macOS 构建是临时（ad-hoc）签名、用 Developer ID 签名，还是另外经过公证。Windows 构建没有签名。
不要假定下载的文件经过公证或证书签名。

## 使用数据

Apollo 不收集也不发送使用数据。

[首页](Home-zh-CN) · [English](Security-and-Privacy)
