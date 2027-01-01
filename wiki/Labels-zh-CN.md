# 标签（Label）中的共享状态

Apollo 的各个客户端（这个桌面应用和 Apollo TUI）通过 apollo-core 的终端标签（label）
共享三件事：用户看过哪些智能体、置顶了哪些智能体，以及用户怎么称呼它们。
在一个客户端上看过某个智能体，它在所有客户端上都不再是
“done”；在一个客户端上置顶，它在所有地方都会置顶。

标签属于终端，因此这些状态随终端一起结束。每个客户端
本来就能收到它们：`events.subscribe` 的快照带有 `labels` 和 `turn`，
每个 `labels` 事件都带有完整的映射。远程终端
（`mac/t7`）的方式相同。

不认识这些标签的客户端仍能正常工作：这里的一切都是
可选的，缺少标签时就按客户端原来的方式处理。

## `apollo.seen=<turn>`：用户看过的最后一个回合

`turn` 是 core 的计数器：终端每次停止工作时加一。

显示智能体：

1. `blocked` 或 `error`：需要你处理。
2. `working`：正在工作。
3. 其他情况（`idle`、`done` 等）：`turn > apollo.seen` 时为 **done**，
   否则为 **idle**。

没有 `apollo.seen` 标签时，对该终端使用你自己的已读规则。
缺少标签不等于 `0`。

写入：

- 用户正在看某个智能体时，写入 `apollo.seen=<turn>`。只在能使它
  变大时写入，缺少时也要写入（这样在别处启动的终端
  也会加入）。
- “正在看”是指真的在人面前：窗口或应用在
  前台，并且该智能体画在屏幕上（速览或浮动视图
  算；被另一个终端盖住的窗格不算）。空房间里亮着的屏幕
  不应清除所有人的“done”。
- 它停留在屏幕上时，每个回合只写一次，而不是每次更新都写：这样
  另一个客户端的“标为未读”就不会被没人看的屏幕
  覆盖。之后再次查看会再次把它调高。
- 回合结束时先有 `status` 事件，再有 `turn` 事件。请根据
  `turn` 事件来判断。
- “标为未读”是唯一会写入更小值的情况：`apollo.seen=<turn - 1>`。回合为 0 时
  还没有任何工作完成，因此没有可标记的内容。
- 客户端启动的终端会得到 `apollo.seen=0`。

以最后写入者为准。回合只计算观察到的进展：智能体从
blocked 变为 idle 而没有再次工作时，回合不变。

你查看某个已完成的条目时，它在原位停留多久由各个
客户端决定。

## `apollo.pinned=1`：置顶

存在且非空：已置顶。写入空值即可取消置顶
（`apollo.pinned=`），这会移除该标签。置顶的智能体排在最前，
按客户端平常的顺序排列。

在桌面应用中，mod 用 `terminal.pin {terminal, pinned}` 置顶，并
从 `agents()` 读取 `pinned`。

## `apollo.name=<text>`、`apollo.name-kind=<kind>`：智能体的名称

用户对智能体的称呼，与输入的完全一致：一行任意文本，最多
1024 字节。名称保存在该机器 core 的文档 `apollo.names` 中，
在那里一个名称只指一个智能体；标签跟随它。规则见
[Agents](https://github.com/apollo-dev-tools/apollo-core/wiki/Agents-zh-CN) 页面。程序只作为标签写入的名称会被接管，
如果另一个智能体已用了它，则加上编号。

`apollo.name-kind` 是该名称所属的智能体种类：那个页面中的词
（`claude`），否则用智能体报告的应用名，再否则用它的程序名。只有该类
智能体在终端中运行时才显示名称；没有种类时不显示。用一次 `terminal.label`
调用同时写入两者。

在桌面应用中，mod 用 `agent.rename {terminal, name}` 命名，并
从 `agents()` 读取 `names`；它们从不自己写入这些标签。

## `apollo.conversation`、`apollo.resume`：智能体如何恢复

智能体的钩子写入 `apollo.conversation`、`apollo.conversation-pid` 和
`apollo.conversation-folder`；第一个看到该智能体的客户端写入 `apollo.resume`。它们只对
所指明的进程有效。[Agents](https://github.com/apollo-dev-tools/apollo-core/wiki/Agents-zh-CN)
页面描述了它们。其他程序不写入它们。

## `apollo.given-pane`、`apollo.given-tab`、`apollo.given-space`：人起的名称

人给显示该终端的窗格、它的标签页和它的空间起的名称。没有起名时就没有该标签：
自动名称从不写入。两个客户端都会写入它们，以及共享[布局](https://github.com/apollo-dev-tools/apollo-core/wiki/Layout-zh-CN)的其他标签：
`apollo.pane`、`apollo.tab-id`、`apollo.pane-number`、`apollo.order`、`apollo.op`、`apollo.by` 和 `apollo.detached`。

core 根据这些标签、标题和文件夹，得出终端、它的标签页和它的空间叫什么。
结果在终端记录的 `names` 中，每个客户端都显示它：

| 对象 | 取第一个存在的 |
| --- | --- |
| 智能体 | 人给它、它的窗格，或它独占的标签页起的名称；`apc run --name` 的名称；它的会话标题；它的文件夹和窗格编号，例如 `api #2` |
| 标签页 | 人给它起的名称；它的第一个智能体的名称；没有智能体时，它的第一个终端的名称，例如 `api #1` |
| 空间 | 人给它起的名称；它的第一个终端所在的检出目录 |

`names.agent` 在标题或文件夹前面带有空间（`Shop · Fix the login`），`names.short` 不带。
人起的名称和 `apc run --name` 的名称单独显示。

## `apollo.group=<标记>`：分布在多台机器上的一个空间

当程序所属的空间分布在多台机器上时，此标签是该空间的标记。它的所有部分使用同一个标记。两个客户端都把它和位置的其他标签一起写入。
当某个部分必须重新创建时，例如较旧的客户端完成了一次启动之后，它从这里取回标记。

## `apollo.space=<id 或名称>`、`apollo.tab=<id 或名称>`：给程序一个位置

带有 `apollo.space` 启动的程序会在该空间得到一个窗格；带有 `apollo.tab`
时在该标签页中。不是 id 的名称会新建一个，下一个使用同一名称的程序
会找到它。得到窗格后，这两个标签都会被移除。

## `apollo.untied=1`：得到窗格的助手

智能体用 `apc run` 启动的助手会随该智能体一起结束。有了自己的窗格后，
它会继续运行：客户端调用 `terminal.keep {outlive_parent: true}`，
并设置此标签。助手被送回时，客户端调用
`terminal.keep {outlive_parent: false}`，并移除此标签。客户端若在没有窗格的
程序上发现此标签，也会这样做：送回它的客户端已经不在了。没有此标签，
说明它启动时就会独立运行，并保持这样。

## `apollo.popup=<writer>`：标签页上方的命令

用户自己的命令，由桌面应用的一个窗口显示在标签页上方。它不在任何布局中。
它的值用 JSON 说明是哪个窗口：`{computer, pid, started_ms}`，即共享
[布局](https://github.com/apollo-dev-tools/apollo-core/wiki/Layout-zh-CN)中的 writer。该窗口不在后，
那台计算机上的下一个窗口会结束该命令。命令得到窗格后，此标签会被移除。

## Apollo TUI 的终端

Apollo TUI 的窗格在共享布局中，所以桌面应用像显示自己的窗格一样显示它们。
带有 `tui.popup` 或 `tui.helper` 标签的终端，以及由它启动的一切，
都属于 Apollo TUI 的某个窗口。桌面应用可以在窗格中显示它，但不会把它放进空间、
恢复其中的智能体或结束它。用户在那里能给它加上的标签只有
智能体的名称。

其他以 `tui.` 开头的标签都只是备注。Apollo TUI 导入的窗格带有
`tui.import.run`，并在没有程序的情况下等待。第一个显示它的窗口会启动程序
（智能体会带着原来的对话和选项继续），并移除此标签。

## 添加更多

标签适合以人的速度变化的小数据。请使用 `apollo.`
前缀。更大或整个应用范围的状态应放在文档中（`doc.get`、
`doc.set`），单个设备的状态留在该设备上。

[首页](Home-zh-CN) · [English](Labels)
