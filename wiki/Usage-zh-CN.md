# 使用

## 空间、标签页与窗格

一个**空间**（space）存放一台机器上的工作，通常对应一个仓库。每个空间有若干**标签页**（tab）。把标签页拆分成**窗格**（pane），就能让终端或 mod 面板并排显示。

未命名的空间跟随它第一个终端所在的文件夹。想要固定的名称时，给空间或标签页命名。
新标签页从当前聚焦终端的文件夹开始。

窗口负责排列终端；[herdr-core](https://github.com/herdrdev/herdr-core) 负责运行终端。
关闭窗口后终端继续运行；关闭窗格或标签页会结束其中的终端。
重启电脑或 core 崩溃后，保留的窗格会回到各自最后所在的文件夹。通过 [OSC 7577](https://www.superlogical.com/rex/docs/build/program-resume) 报告了如何恢复的程序会在那里重新启动；其他窗格得到一个新的 shell。

Claude Code 和 Copilot 会回到同一个对话。Copilot 自己报告如何恢复；对于本机上的 Claude Code，Apollo 在窗口打开时替它报告。Claude Code 会保留启动时的选项，它的第一条消息不会再次发送。如果 Apollo 无法原样带回所有内容，该窗格会得到一个 shell：例如遇到不认识的选项、带换行的值或过长的命令。此功能需要 herdr-core 0.1.23 或更高版本：先在 **Settings → Updates** 中更新，再在新终端中打开智能体。在 settings.json 中设置 `"restore_agents": false` 可以关闭 Apollo 负责的部分。

在 Windows 上，herdr-core 以管理员身份运行时，两者都不会恢复。在 WSL 中，或设置了 `CLAUDE_CONFIG_DIR` 时，Claude Code 不会恢复。

在默认布局中，点击隐藏标签页的数量，可以查看该侧边缘之外的标签页。**Settings → Look** 控制窗格间距、空间标记、侧边栏按钮，以及辅助智能体是否默认折叠。

在 Windows 上，在 **Settings → Machines** 中选择一个 WSL 发行版并重启 Apollo 即可切换。之后本地的终端、智能体和文件都使用该发行版。Apollo 及其设置仍留在 Windows 上。

## 智能体

智能体侧边栏把各个空间里的智能体汇集到一个列表中，包括由其他智能体启动的工作者。
会报告状态的智能体显示为：

| 状态 | 含义 |
|---|---|
| **Working** | 仍在忙 |
| **Blocked** | 正在等你 |
| **Done** | 在你看别处时已完成 |
| **Idle** | 没有在工作，或者是你已看过的已完成智能体 |

在 **Settings → Alerts** 中选择在 Apollo 内还是通过操作系统显示通知。可以在那里发送一条测试通知，检查系统能否送达。

点击一个智能体即可查看它。没有窗格的工作者会以**速览**（peek）方式打开，浮在你的标签页上方。想让它和其他工作并排时，把它保留为标签页。
在终端文字中按住 Ctrl 点击一个活动终端的地址即可速览；macOS 上用 Cmd 点击。
像 `t7` 这样的地址，指与显示它的终端在同一台机器上的终端。`vps/t7` 指另一台机器上的终端。

## 文件与更改

**Files** 显示空间的文件夹；**Changes** 列出 Git 认为已更改的内容，以及增加和删除的行数。两者都从标签栏打开。

## 链接与路径

按住 Cmd 点击（macOS）或 Ctrl 点击（Windows）网址即可打开它；点击文件路径则会在它所在的文件夹（Finder 或资源管理器）中选中该文件，而不是打开它。

识别链接的方式与 [SonicTerm](https://github.com/D0n9X1n/SonicTerm) 相同：

- 网址：`http`、`https`、`mailto`、`file`，以及 `ftp`、`ssh`、`git`、`tel` 等。
- 实际存在的路径：绝对路径、`~/`、`./`、相对路径和单独的文件名（在终端所在文件夹中）、`$HOME/…`、Windows 盘符路径和 `\\server\share` 路径，以及带空格或加引号的路径。
- `file.rs:12:3` 和 `file.rs:12-20`，以及 `Read(…)`、`[label](…)` 或 `key=…` 中的路径。

程序把网址拆到多行时，只要有括号把它闭合，仍能完整打开：`(https://…` / `…)`，以及 Claude Code 带行号的 diff 或 markdown 视图中的 markdown 链接。

## 选择文字

在 macOS 上，Cmd+A 选中终端的整个屏幕和回滚内容，随后可用 Cmd+C 复制。
在 vim 和其他使用备用屏幕的应用中，只选中当前屏幕。
Linux 和 Windows 把 Ctrl+A 留给 shell；需要时可在 `keys.json` 中绑定 `terminal.select_all`。

## 其他机器

在 **Settings → Machines** 或侧边栏的 Add machine 操作中添加 SSH 机器。
从 SSH 配置中选择一台主机，或输入 SSH 连接它的方式。
该机器上的空间在那台机器上运行终端，而不是在你的电脑上。

每台机器把自己的空间、标签页和拆分保存在它的 core 中。连接到它的各个屏幕共享这一结构和活动终端，但各自保留焦点和缩放。
只要远程机器和 core 保持运行，关闭本地窗口或让笔记本睡眠都不会中断远程工作。

[首页](Home-zh-CN) · [English](Usage)
