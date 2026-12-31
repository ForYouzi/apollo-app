# 使用

## 空间、标签页与窗格

一个**空间**（space）存放一台机器上的工作，通常对应一个仓库。每个空间有若干**标签页**（tab）。把标签页拆分成**窗格**（pane），就能让终端或 mod 面板并排显示。

未命名的空间跟随它第一个终端所在的文件夹。想要固定的名称时，给空间或标签页命名。
新标签页从当前聚焦终端的文件夹开始。

窗口负责排列终端；[apollo-core](https://github.com/apollo-dev-tools/apollo-core) 负责运行终端。
关闭窗口后终端继续运行；关闭窗格或标签页会结束其中的终端。
同一个 core 上的 [Apollo TUI](https://github.com/apollo-dev-tools/apollo-tui) 有相同的空间、标签页和窗格：关闭一个，打开另一个，然后继续工作。[布局文档](https://github.com/apollo-dev-tools/apollo-core/wiki/Layout-zh-CN)说明两者共享什么。
智能体启动的助手会随该智能体一起结束。给助手一个自己的标签页或窗格，它就会继续运行；**Send back** 会让它重新跟随该智能体。
重启电脑或 core 崩溃后，保留的窗格会回到各自最后所在的文件夹。通过 [OSC 7577](https://www.superlogical.com/rex/docs/build/program-resume) 报告了如何恢复的程序会在那里重新启动；其他窗格得到一个新的 shell。

智能体会回到同一个对话：见[回到对话中](#回到对话中)。

如果智能体要恢复时它的文件夹已不存在，它的窗格会等待并保留对话。一条通知会说明缺少哪个文件夹。文件夹重新出现后，智能体会自动启动。要在另一个文件夹中启动它，请点击该通知，或在命令面板中选择 **Start in another folder…**。智能体可能只能在对话所属的文件夹中找到该对话。

apollo-core 重启时，或与其他机器的连接中断时，程序会继续运行。这段时间里你输入或粘贴的内容，会在恢复后按顺序全部送到同一个程序。如果超过 10 秒、内容多于 64 KB，或那里运行的已是另一个程序，这些内容会全部丢弃，这样就不会只运行半行命令。`app.log` 会记录这一点。如果其他机器上的 apollo-core 早于 0.1.0，这段时间里输入的内容不会保留。

在默认布局中，当前标签页下方有一条线。转动的标记表示智能体正在该标签页中工作，圆点表示它需要你或已完成。名称后面的 `#2` 是切换到该标签页的按键编号。在 Windows 上，盾牌标记以管理员身份运行的标签页。双击标签页可以重命名它。双击窗格标题可以重命名其中的智能体；没有智能体运行时，重命名窗格。F2 始终重命名窗格。右键点击空间，可以选择 **New tab**、**Move up**、**Move down** 等。

用命令面板中的 **Move pane to…** 可以把窗格移到另一个标签页、新标签页或另一个空间。其中的程序会继续运行。窗格始终留在它的机器上。**Next pane** 和 **Previous pane** 依次切换标签页中的窗格。**Go back to the last pane** 回到你之前所在的窗格，即使它在另一个标签页或空间中（macOS 上是 Cmd+;）。

命令面板（macOS 上按 Cmd+Shift+P，其他系统按 Ctrl+Shift+P）按名称列出 Apollo 的全部操作，有按键的也会显示按键，让你不必离开键盘。空间、标签页、窗格、智能体和机器的右键菜单中的操作都在里面，也可以前往或启动智能体。`keys.json` 中的按键可以需要先按另一个键，例如 `ctrl-b x`。命令面板和按键列表会显示这样的按键；菜单和提示不会显示。其中大多数也是[命令](Commands-zh-CN)：可以用 `apollo-app do` 运行，或在 `keys.json` 中为它绑定按键。

在默认布局中，点击隐藏标签页的数量，可以查看该侧边缘之外的标签页。侧边栏是一个整体列表：这台电脑一个框，每台其他机器各一个框，框里用卡片显示空间和智能体。它作为整体滚动，并且只在放不下时才滚动。空间的卡片上有一条该空间颜色的竖条，名称下面是文件夹和 Git 分支；侧边栏较窄时不显示分支。你所在的空间和智能体有底色，竖条也更醒目，并使用空间的颜色。智能体的卡片也有同样的空间颜色竖条，上面是任务，下面是状态、所在空间和持续时间。侧边栏按钮把它折叠成一列图标，圆点用状态的颜色表示正在工作、需要你或已完成。只有点击按钮才会折叠。再次点击按钮即可恢复全部内容和原来的宽度，也可以把图标列的边缘拖宽来展开。在 **Settings → Look** 中可以改为隐藏侧边栏，还可以控制窗格间距和空间标记。

在 Windows 上，在 **Settings → Machines** 中选择一个 WSL 发行版并重启 Apollo 即可切换。之后本地的终端、智能体和文件都使用该发行版。Apollo 及其设置仍留在 Windows 上。

## 智能体

智能体侧边栏把各个空间里的智能体汇集到一个列表中。由其他智能体启动的智能体排在启动它的智能体下方，向右缩进，图标前有一个小小的 ↳。它在列表中随启动它的智能体一起移动；它需要你时，两者会一起上移。**Keep as a tab** 会在同一空间里给它一个标签页，此后它就和别的智能体一样是一张卡片。智能体启动的服务器或测试不是智能体，所以不在列表中。**Agents** 旁边的按钮用来排序：需要你的排在前面，或者按空间分组。
会报告状态的智能体显示为：

| 状态 | 含义 |
|---|---|
| **Working** | 仍在忙 |
| **Needs you** | 正在等你 |
| **Done** | 在你看别处时已完成 |
| **Idle** | 没有在工作，或者是你已看过的已完成智能体 |

由其他智能体启动、且没有窗格的智能体不会显示 **Done**：它向启动它的智能体报告，而不是向你报告。

标签页旁边的 **+** 按钮用来启动智能体。在 **Settings → Agents** 中选择它列出哪些智能体。之后安装的智能体会自动列出，直到你关闭它。关闭某个智能体不会停止正在运行的它。对于尚未安装的智能体，**Install** 会在新标签页中运行其厂商提供的命令。该页面会先显示这条命令。有些智能体没有 **Install** 按钮，因为 Apollo 不知道它们的安装命令。

在 **Settings → Alerts** 中选择在 Apollo 内还是通过操作系统显示通知。可以在那里发送一条测试通知，检查系统能否送达。提醒会等待一秒：智能体在这段时间内自己继续工作时，不会有提醒。由其他智能体启动的智能体需要你时会提醒一次，完成时不提醒。命令面板中的 **Go to the newest alert**（macOS 上是 Cmd+Shift+A）会带你到最近需要你或已完成的智能体。脚本可以用 `apollo-app do app.notify --title "Build done"` 显示自己的消息。如果不想看到关于智能体的通知，但保留声音，见[只在文件中的设置](Customize-zh-CN#只在文件中的设置)。

右键点击智能体或它的窗格并选择 **Rename agent**，可以为它命名。命令面板中也有这一项，用于你当前所在的智能体。每个智能体都可以命名，包括由其他智能体启动的和其他机器上的。右键点击智能体还可以把它连同它启动的智能体固定到顶部、中断它、拆分它的窗格或关闭它；选择 **Use its own title** 会去掉你起的名称。

你没有起名时，智能体以它的会话标题命名；还没有标题时，以它的文件夹和窗格编号命名，例如 `api #2`。标签页以它的第一个智能体命名，空间以它的第一个终端所在的检出目录命名。Apollo TUI、`apc ls` 和智能体之间的消息使用同样的名称，并在前面加上空间：`Shop · Fix the login`。

一个名称在它的机器上只指一个智能体。如果那里已有另一个智能体用了它，输入框会显示 **Agent name already in use**。如果两个智能体还是得到了同一个名称，例如两个程序同时命名，较早的那个保留它，后一个得到带编号的名称，例如 `Fix login 2`。

名称由 apollo-core 保存。Apollo、apollo-core 或电脑重启后它仍然在，每个窗口和 Apollo TUI 都会显示它。名称属于这个智能体：它结束后，或者终端中运行另一类智能体时，显示平常的名称，别的智能体也可以使用这个名称。这个智能体再次在那里运行时，你起的名称会恢复。

在 shell 中，需要终端的命令也接受这个名称：`apollo-app do agent.focus --terminal "Fix login"`。像 `t7` 这样的地址优先于名称。`box/Fix login` 只表示机器 `box` 上的那个智能体。两台机器上的智能体同名时，单独使用这个名称会被拒绝，错误信息会列出它们的地址。

窗格的名称是下面各项中最先有的一项：

1. 你给其中智能体起的名称
2. 你给窗格起的名称
3. 其中智能体所说的正在做的事，或智能体自己的名称，例如 `Claude Code`
4. 所在空间和一个编号，例如 `storefront #1`

编号是创建窗格时该空间中最小的空闲编号，在你关闭窗格之前一直属于它。标签页先显示你给标签页起的名称，再显示你给其聚焦窗格中智能体起的名称。

点击一个智能体即可查看它，也可以用切换到下一个和上一个智能体的按键从上到下浏览列表：Alt+↓ 和 Alt+↑，macOS 上是 Cmd+] 和 Cmd+[。没有窗格的智能体会以**速览**（peek）方式打开，浮在你的标签页上方。在底部的输入框里给它写消息：Enter 发送，Shift+Enter、Alt+Enter 或 Ctrl+J 换行。Tab 把按键交给它的程序，用来回答带选项的提问；再按 Tab 回到输入框。正在提问的智能体收不到文字：请用按键回答。在输入框里按 Esc 会关闭速览，没有发送的内容下次打开时还在。关闭速览后它继续运行，用按键、菜单或命令面板的 **Close pane** 关闭也一样。前往某个标签页或空间也会关闭速览。它结束后，你会回到启动它的智能体。想让它和其他工作并排时，把它保留为标签页。右键点击它可以直接保留，也可以结束它。

![以速览方式打开的智能体，浮在启动它的智能体的标签页上方：顶部是它的名称、它正在工作以及由谁启动，中间是它的工作，底部是写有一条消息的输入框](https://raw.githubusercontent.com/apollo-dev-tools/apollo-app/main/assets/screenshots/child.png)

在终端文字中按住 Ctrl 点击一个活动终端的地址即可速览；macOS 上用 Cmd 点击。
像 `t7` 这样的地址，指与显示它的终端在同一台机器上的终端。`vps/t7` 指另一台机器上的终端。

### 回到对话中

崩溃、重启、更新或关机之后，智能体会回到它打开着的对话中。这适用于本机、其他机器和 WSL。

为此，请在智能体运行的机器上安装一次它的**钩子**（hook）。钩子是一个小脚本，它告诉 apollo-core 哪个对话是打开的：

```sh
apollo-app integration install claude
apollo-app integration install codex --machine box
apollo-app integration status
apollo-app integration update
apollo-app integration uninstall claude
```

- 这些智能体有钩子：`pi`、`omp`、`claude`、`codex`、`copilot`、`devin`、`droid`、`kimi`、`opencode`、`kilo`、`hermes`、`qodercli`、`qwen`、`cursor`、`mastracode`、`antigravity-cli`、`grok` 和 `letta`。
- `status` 说明哪些钩子已安装并且是最新的。`update` 替换过期的钩子，并修复不完整的钩子。
- `install` 把钩子加进智能体的设置，`uninstall` 把它去掉。这些文件中的其他内容保持不变。如果你在此期间保存了文件，Apollo 会重新读取它，并在当前内容上修改。你的更改绝不会丢失。
- Apollo TUI 使用同样的钩子。

没有钩子时，只要 Apollo 开着，本机上的 Claude Code 仍然会恢复。Copilot 和 Pi 也会自己告诉 apollo-core。

智能体恢复时带着启动时的选项，权限绝不会变多，它的第一条消息也不会再次发送。如果做不到，窗格会得到一个 shell：例如遇到 Apollo 不认识的选项、带换行的值或过长的命令。Apollo 认识 Claude Code 和 Codex 的选项。其他智能体只有在启动时没有选项，或者只带选择对话的选项时才会恢复。

在两个终端中打开的同一个对话，会回到较新的那个终端；另一个得到一个 shell。在 Windows 上，apollo-core 以管理员身份运行时，任何智能体都不会恢复；设置了 `CLAUDE_CONFIG_DIR` 或 `CODEX_HOME` 时，Claude Code 和 Codex 不会恢复。在 settings.json 中设置 `"restore_agents": false`，就不会有智能体恢复。你在 Apollo TUI 中启动的智能体遵循 Apollo TUI 的设置。

### 后台的智能体

智能体可以在没有标签页的情况下继续运行。右键点击标签页并选择 **Close, keep agents**：标签页关闭，其中的智能体继续运行，其他程序（例如 shell 和服务器）都会结束。**Close** 仍然会结束其中的一切。如果由它启动的智能体也会随之结束，而且仍在工作或在等待你，Apollo 会先询问。对于单个智能体，右键点击它的卡片并选择 **Keep in the background**。最后一个标签页会连同其空间一起关闭。如果其中有程序会结束，Apollo 会先询问。

这些智能体在列表末尾的 **Background** 分组中，它们启动的智能体排在它们下方。置顶的智能体留在 **Pinned** 中。由脚本或 Apollo TUI 留下、没有窗格的智能体也在其中。它们和其他智能体一样计数和提醒，也可以用按键、选择器（**Go to space or tab…**）和命令面板到达。

点击一个即可在**速览**中查看它。右键点击它有更多选项：**Keep as a tab** 把它带回原来的空间，如果该空间已不在，则带到当前显示的空间。**End** 结束它。

![侧边栏：两个智能体缩进排在启动它们的智能体下方，Background 分组中有一个智能体，另一个智能体的菜单中有 Keep in the background](https://raw.githubusercontent.com/apollo-dev-tools/apollo-app/main/assets/screenshots/background.png)

关闭窗口后，以及 apollo-core 或电脑重启后，它们仍然在那里。

## Git 工作树

Git 工作树是一个仓库的另一个检出，有自己的分支。在 Apollo 中它有自己的空间，可以在本机，也可以在另一台机器上。右键点击一个空间，可以选择 **New worktree**、**Open worktree** 和 **Remove worktree**；命令面板中也有它们。

新的工作树放在 `~/.apollo/worktrees/<仓库>/<分支>`。settings.json 中的 `"worktrees": { "directory": "..." }` 可以选择另一个文件夹。

智能体和脚本可以用命令做同样的事。在 shell 中，它们针对你所在的仓库：

```sh
apollo-app do worktree.new --from main
apollo-app do worktree.list
apollo-app do worktree.open --branch fix-login
apollo-app do worktree.remove --branch fix-login --confirmed true
```

`worktree.new` 从当前提交开始一个新分支，或者从 `--from` 开始。没有 `--branch` 时，它会选一个名称，例如 `worktree/calm-river-3f2a`。`--path` 选择文件夹，`--name` 选择空间的名称。

移除工作树会关闭它的空间，并保留它的分支。Git 忽略的文件会一起删除。如果会丢失未提交的更改、不在任何分支上的提交，或子模块中未推送的提交，对话框会先说明。这时命令会拒绝，直到你传入 `--force true`。

## 文件与更改

**Files** 在终端旁边显示空间的文件夹。**Changes** 在终端的位置显示仓库中更改的内容。两者都从标签栏打开，也可以在命令面板中用 **Show files** 和 **Show Git changes** 打开，键盘焦点会随之移到那里。

在 **Files** 中，↑ 和 ↓ 移动，→ 和 ← 展开和收起文件夹，Enter 打开文件或文件夹，Esc 返回：从文件回到列表，从列表回到终端。

## 审阅更改

点击 **Changes** 打开它。再点一次、按 Esc、按关闭标签页的按键，或前往任意标签页、空间或智能体，都会回到终端。它停留在你打开它时的仓库，无论是在这台电脑还是另一台机器上，并保留你的位置。

它把所有更改过的文件放在同一个滚动列表中：先是源代码，然后是测试、文档和生成的文件。

- **Uncommitted**：自上次提交以来的所有更改。
- **New since 14:05**：只显示你给出评论或勾选文件之后的更改，即使智能体已经提交。智能体处理过你的评论后，Changes 会打开这个视图。
- **Whole branch**：这个分支离开主分支以来的所有更改，无论是否已提交。没有未提交的更改时，Changes 会打开这个视图。

视图中有内容时才会显示。

- **长行**会自动换行。换行后的每一行前面都有箭头（↪）。**Wrap** 可关闭换行：每行只占一行，用底部的滚动条左右滚动代码。行号和符号始终可见。
- **Side by side** 把旧文本放在左边，新文本放在右边。它需要较宽的窗口。关闭 **Wrap** 后，两边会一起左右滚动。
- **更改的词**会在每个更改的行中标出。
- **隐藏的代码**：点击 **Show 42 unchanged lines** 即可阅读。
- **Find** 在当前视图的所有文件中查找，包括折叠的文件。输入大写字母时区分大小写。有文件无法查找时会说明。
- **已看过**：读完一个文件后勾选它，它就会折叠，并显示下一个文件。如果文件之后又有更改，它会重新展开并显示 **Changed**。Apollo 无法读取的文件没有勾选框：这个仓库中的另一个仓库，或超过 20 MB 的新文件。

智能体编辑文件时，你正在读的那一行会留在原位。更改超过 1,500 行的文件一开始是折叠的，每个视图最多列出前 1,000 个文件。每行最多显示前 10,000 个字符。复制时只包含屏幕上选中的行。

### 给智能体的评论

1. 点击一行，写下应该怎么改。Enter 添加评论；Shift+Enter 换行。评论会留在它所在的行下面，重启后仍然存在。还没有添加的文字会作为草稿留在那里，直到 Apollo 关闭。
2. 点击 **Give 2 comments to Claude**。Apollo 会显示那个智能体，并把评论放进它的消息框。
3. 在那里阅读评论，需要时可以补充，然后自己按 Enter。Apollo 从不替你发送。
4. 智能体完成后再次打开 Changes。每条评论会显示 **Code changed since** 或 **No change here**。满意后点击 **Resolve**，或点击 **Ask again** 修改后再次交给智能体。

按钮只提供在这个仓库中工作的智能体。有多个时由你选择；一个都没有时，它会复制评论。Apollo 只说代码有更改，从不说已经修好；无法判断时什么也不说。已交出的评论会在你点击 Resolve 后，或文件原样提交后消失。

### 右键菜单

右键点击一行可以：评论、询问智能体、在该行打开文件、复制和撤销。选中文本时，询问和复制使用选中的内容。右键点击一个文件可以：标记为已看过、打开、在 Finder（Windows 上为 Explorer）中显示、复制路径和撤销。命令面板中的 **Git changes: actions for this line…** 会为键盘所在的行打开同一个菜单。

**Open in …** 列出它找到的编辑器：VS Code、Cursor、Zed、Sublime Text、Xcode、Neovim、Vim 和 Helix。`$VISUAL` 或 `$EDITOR` 中指定的编辑器排在最前。在终端中运行的编辑器会在该空间的新标签页中打开。没有其他编辑器时，**Open with its app** 使用系统打开这类文件的应用。对于另一台机器，只提供终端编辑器。

### 撤销

**Undo this change…** 撤销你点击的那一行周围的更改，**Undo changes in this file…** 撤销整个文件的更改。在 **New since** 中，文件会回到你上次查看时的样子。Apollo 会先询问，**Put back** 可以恢复更改。

如果文件在你阅读之后有更改、已暂存、存在冲突，或含有 Git 不显示的内容（例如混合的换行符），则不会撤销任何内容。在无法链接文件的磁盘（例如某些网络驱动器）上，这里也不提供撤销。如果智能体恰好在那一刻写入文件，会保留它的版本。撤销前的文件还会保存在仓库的 Git 文件夹中的 `apollo-undo` 下；不再需要时可以删除这些副本。

### 提交

**Commit all** 用你填写的信息提交所有未提交的文件。勾选了部分文件时，按钮显示 **Commit 3 viewed**，只提交这些文件。它提交的是屏幕上显示的内容：智能体之后写入的内容仍未提交，并会接着显示出来。如果期间有新的提交或切换了分支，或文件的暂存版本不是屏幕上的版本，则会停止。**Commit all** 也会提交你之前暂存的文件，与 `git add -A` 相同。它会说明有多少文件 Git 无法纳入。仓库的提交钩子仍可能改变提交的内容；Apollo 会说明。

提交或撤销时，Apollo 会持有 Git 自己的锁，因此没有人能在中途暂存或提交。此时尝试的智能体会收到 Git 的“索引已锁定”消息，可以稍后再试。

有文件存在冲突，或合并、变基尚未完成时，不能提交。在其他视图中，**Commit 3 uncommitted files…** 会带你前往可以提交的视图。

### 按键

| 按键 | 作用 |
| --- | --- |
| ↑ ↓ | 上一行或下一行 |
| `n` `p` | 下一处或上一处更改 |
| `Shift+N` `Shift+P` | 下一个或上一个文件 |
| Enter | 评论该行、折叠文件，或显示隐藏的代码 |
| `c` | 评论该行 |
| `v` | 将文件勾选为已看过 |
| `w` | 打开或关闭换行 |
| `s` | 打开或关闭并排显示 |
| `/`、Cmd+F（macOS）、Ctrl+F | 查找；Enter 和 Shift+Enter 在结果之间移动 |
| Cmd+Enter（macOS）、Ctrl+Enter | 把评论交给智能体 |
| Esc | 关闭评论框或查找，然后回到终端 |

## 链接与路径

按住 Cmd 点击（macOS）或 Ctrl 点击（Windows 和 Linux）网址即可打开它；点击文件路径则会在它所在的文件夹（Finder 或资源管理器）中选中该文件，而不是打开它。
按住该键但不点击时，链接会带下划线，旁边的小框显示完整的网址或路径。过长的内容会在末尾截断。有些程序（例如 Claude Code）在你指向链接时会显示自己的小框。按住该键时，会换成 Apollo 的小框。普通点击会交给程序。
在其他机器的终端中，小框以机器名开头，例如 `devbox:/home/sam/proj`。在那里点击路径，会在那台机器上该路径所在的文件夹中打开一个新标签页。

识别链接的方式与 [SonicTerm](https://github.com/D0n9X1n/SonicTerm) 相同：

- 网址：`http`、`https`、`mailto`、`file`，以及 `ftp`、`ssh`、`git`、`tel` 等。
- 实际存在的路径：绝对路径、`~/`、`./`、相对路径和单独的文件名（在终端所在文件夹中）、`$HOME/…`、Windows 盘符路径和 `\\server\share` 路径，以及带空格或加引号的路径。
- `file.rs:12:3` 和 `file.rs:12-20`，以及 `Read(…)`、`[label](…)` 或 `key=…` 中的路径。

程序把链接拆到多行时，仍能完整打开：

- 有括号闭合的网址：`(https://…` / `…)`，以及 Claude Code 带行号的 diff 或 markdown 视图中的网址。
- 位于行首（前面可以有项目符号）、一直写到右边缘、并从首字母正下方继续的网址或绝对路径。路径必须存在。
- 在 tmux 等全屏程序中，越过右边缘进入下一行的网址。

如果 Apollo 无法判断被拆开的网址在哪里结束，就不会显示链接，而不是打开被截断的地址。

## 程序看到的终端名称

Apollo 告诉程序自己是 `kitty`：`TERM_PROGRAM` 是 `kitty`，程序询问终端时（XTVERSION），终端回答 `kitty apollo <version>`。`TERM` 是 `xterm-256color`。程序不认识 Apollo 这个名称，而这个名称能让它们使用 Apollo 支持的功能，例如图像。Claude Code 只在名称以 `kitty` 或 `ghostty` 开头时显示图像；名称以 `ghostty` 开头时，它还会在普通点击时打开链接。已经在运行的终端保留启动时的名称。

## 选择文字

在 macOS 上，Cmd+A 选中终端的整个屏幕和回滚内容，随后可用 Cmd+C 复制。
在 vim 和其他使用备用屏幕的应用中，只选中当前屏幕。
Linux 和 Windows 把 Ctrl+A 留给 shell；需要时可在 `keys.json` 中绑定 `terminal.select_all`。

## 清空终端与查看历史

命令面板中的 **Empty terminal**（macOS 上是 Cmd+K）会清除屏幕和历史。你正在输入的那一行会保留。全屏程序不受影响。

**Open history in editor** 打开终端输出过的全部内容，最多为最新的 8 MB。它使用 `$VISUAL`，其次是 `$EDITOR`，再次是 Changes 中 **Open in …** 找到的第一个编辑器。在终端中运行的编辑器会在新标签页中打开，关闭它时会删除对应的文件。有自己窗口的编辑器会把文件留在临时文件夹中。另一台机器上终端的历史会在那台机器上打开，并使用在终端中运行的编辑器；那台机器需要有 `sh`。

## 其他机器

在 **Settings → Machines**、侧边栏的 Add a machine 操作或命令面板中添加 SSH 机器。
从 SSH 配置中选择一台主机，或输入 SSH 连接它的方式，例如 `sam@lisbon` 或 `ssh -p 2222 sam@lisbon`。

随后 Apollo 会连接，并说明还需要什么：

- **那里还没有 apollo-core。** 点击 **Install and add**。Apollo 会把它放到你在那台机器上的主目录里。不需要管理员权限，在你点击之前不会安装任何东西。安装时可以关闭窗口。那里的版本太旧时，按钮显示 **Update and add**。
- **第一次连接的机器。** 把指纹与该机器的管理者或服务商提供的指纹比较，然后点击 **Trust and connect**。
- **密码、密钥口令或验证码。** 在框中输入。参见 [Apollo 如何处理它](Security-and-Privacy-zh-CN#其他机器的密码)。
- **其他问题。** 点击 **Answer in the terminal**，在终端里回答。

以后 SSH 需要你重新登录时，点击该机器旁边的 **Sign in**。

右键点击侧边栏中的机器即可管理它。命令面板和 **Settings → Machines** 中有同样的操作：

- **Rename。** 机器默认以主机名命名。你可以起一个最多 32 个字符的名称，由字母、数字、空格、`-`、`_` 或 `.` 组成，例如 `Dev Box`。Apollo 按你输入的样子显示；命令和地址使用小写字母，并用 `-` 代替空格：`dev-box`。它的终端会继续运行。
- **Disconnect。** Apollo 断开与该机器的连接。它的终端和智能体在那里继续运行，它的框仍留在侧边栏中。点击 **Connect** 即可恢复全部内容。在此之前，这台电脑上的 `apc` 也不会连接该机器，重启后也是如此。
- **Update apollo-core。** 把这台电脑的 apollo-core 复制到该机器。它的终端会继续运行。那里的版本太旧、无法完成你的操作时，会出现一条通知；点击它即可更新。
- **Remove。** Apollo 忘记该机器。它的终端在那里继续运行。

在没有 WSL 的 Windows 上，Apollo 不能询问密码，也不能信任新机器。框中会说明该怎么做。

该机器上的空间在那台机器上运行终端，而不是在你的电脑上。

你添加的每台机器在侧边栏里都有自己的框，里面是它的空间和智能体。点击框的名称可以收起或展开它；收起后仍会标出需要你的智能体。远程窗格的标题以机器和空间的名称开头。

无法连接某台机器时，它的框会显示 **away** 和已断开多久。那台机器上的内容会变暗，并显示它之前在做什么，例如 **Was working**。它的终端上方会有一条说明：Apollo 正在重试，或者你需要做什么。

每台机器把自己的空间、标签页和拆分保存在它的 core 中。连接到它的各个屏幕共享这一结构和活动终端，但各自保留焦点和缩放。
只要远程机器和 core 保持运行，关闭本地窗口或让笔记本睡眠都不会中断远程工作。

## 在 shell 中

`apollo-app --help` 列出这个命令能做什么。下面的功能不需要窗口，也不需要 apollo-core：

### 用 Tab 补全命令

`apollo-app completion` 会打印适用于你的 shell 的脚本。它补全 `apollo-app` 的各个用法、每个[命令](Commands-zh-CN)及其参数。在 shell 启动时加载它：

| Shell | 要添加的一行 | 文件 |
| --- | --- | --- |
| zsh | `source <(apollo-app completion zsh)` | `~/.zshrc`，放在 `compinit` 之后 |
| bash | `eval "$(apollo-app completion bash)"` | `~/.bashrc` |
| fish | `apollo-app completion fish \| source` | `~/.config/fish/config.fish` |
| PowerShell | `apollo-app completion powershell \| Out-String \| Invoke-Expression` | `$PROFILE` |

### 检查你的设置

`apollo-app check-settings` 读取 `settings.json`、`keys.json`、`programs.json`、你的主题和布局，不会更改它们。它会说明哪些内容不起作用以及原因，并指出 Apollo 没有的设置。如果有错误，退出码为 1。

### 报告问题

`apollo-app report` 打印问题报告所需的内容，可以直接粘贴：

- Apollo 和 apollo-core 的版本，以及 apollo-core 是否在运行
- 系统和 shell
- 设置是否正常，以及 Apollo 是否检查更新
- 你自己的 mod、布局和主题的数量，以及日志中的错误数量
- 已打开窗口中空间、标签页、终端和其他机器的数量

其中没有你的名称、文件夹、文字或设置。它不发送任何内容，也不会启动 apollo-core。

## 日志

Apollo 在自己的主目录 `~/.config/apollo-app` 中写入 `app.log`。每条记录占一行：UTC 时间、级别、应用及其进程 ID，以及发生的事情。

```text
2026-12-29T17:30:12.123Z info  app[4242]: started, Apollo 1.0.1
2026-12-29T17:30:12.391Z info  app[4242]: connected to apollo-core 0.1.0
2026-12-29T17:31:40.007Z info  app[4242]: machine "devbox": unreachable
2026-12-29T17:32:08.310Z error app[4242]: cannot end t7 (agent "Fix login", pane "server", space "storefront"): core says unavailable
```

终端用它的地址指明，并在括号中写出你给它的智能体、窗格和空间起的名称，没有的则省略。
apollo-core 用同样的格式写入它自己的[日志](https://github.com/apollo-dev-tools/apollo-core/wiki/Usage-zh-CN#日志)。

在 `settings.json` 中选择记录多少内容：

```json
{ "log": "info" }
```

| 级别 | 增加的内容 |
| --- | --- |
| `error` | 某件事没有成功，你失去了某些内容，或可能需要处理 |
| `info` | 应用的运行过程：启动和结束、apollo-core 和机器的连接与断开、更新，以及失败的 mod。这是默认级别 |
| `debug` | 有助于查找故障的内容，例如每次重新尝试连接，以及终端的启动和结束 |

保存文件后，修改立即生效。`APOLLO_APP_LOG=debug` 只为一次启动设置级别，优先于设置。

反复失败的事情只在开始失败时记录一行，之后的每次尝试都是 `debug`。恢复正常时，可能会再记录一行。
日志达到 1 MB 时会移到 `app.log.1`，替换更旧的那份。最多只有这两个文件。

日志绝不包含你输入的内容、程序的输出、提示词和消息、程序的参数、剪贴板、文档和设置的内容，以及密钥。
ssh、服务器、智能体或 mod 给出的信息可能引用这些内容。因此日志用 Apollo 自己的话说明什么失败了，并附上错误代码。
日志会包含终端地址，你给智能体、窗格和空间起的名称，机器和 mod 的名称，以及 Apollo 主目录中的路径。
从 shell 启动的窗口只在那里输出它无法启动的原因。

[首页](Home-zh-CN) · [English](Usage)
