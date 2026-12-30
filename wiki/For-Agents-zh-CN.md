# 给智能体

```sh
apollo-app --skill
```

它会打印智能体操作窗口的指南。`apc --skill` 打印运行程序和其他智能体的指南。
用 apollo-core（`apc`）运行和协调程序；用应用改变你看到的内容。

```sh
apollo-app ls
apollo-app status
apollo-app commands
```

前两个查看已打开的窗口。命令列表在没有窗口时也能使用。
参数见[命令参考](Commands-zh-CN)。

```sh
apollo-app ls --space api
apollo-app ls --mine --table
apollo-app commands --schema
```

- `--space` 接受空间的 id 或名称；`--mine` 是你自己的终端所在的空间。没有窗格的助手算在启动它的智能体所在的空间里。
- `--table` 为每个终端打印一行，便于阅读；不加时 `ls` 打印 JSON。后台的智能体在空间和标签页两列显示 `-`。
- 使用 `--space` 或 `--mine` 时，不列出后台的智能体：它们不在任何空间里。
- `--schema` 打印 JSON Schema：每个参数的类型，以及每个命令、`ls` 和 `status` 的回答。

```sh
apollo-app do pane.info --pane w1:p2
apollo-app do pane.resize --pane w1:p2 --direction right --share 0.3
```

`pane.info` 说明一个窗格在标签页中的位置：以像素和行列表示的位置和大小、它在周围拆分中所占的比例，以及每一侧的窗格（在边缘时为 `null`）。对不在前面的标签页也有效。
`pane.resize` 加上 `share` 时，把该方向上最近的拆分按这个比例分给该窗格，并回答它最终的比例。任何一侧都不会小于二十分之一。

Apollo 每次启动都会写入 `~/.config/apollo-app/AGENTS.md`：这是已安装的指南，涵盖设置、布局、命令和 mod，旁边的 `.d.ts` 文件是完整 API。

Apollo 各客户端通过终端标签（label）共享用户看过哪些智能体、置顶了哪些智能体，以及它们的名称；见[标签（Label）](Labels-zh-CN)。

[首页](Home-zh-CN) · [English](For-Agents)
