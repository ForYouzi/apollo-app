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

Apollo 每次启动都会写入 `~/.config/apollo-app/AGENTS.md`：这是已安装的指南，涵盖设置、布局、命令和 mod，旁边的 `.d.ts` 文件是完整 API。

Apollo 各客户端通过终端标签（label）共享用户看过哪些智能体、置顶了哪些智能体，以及它们的名称；见[标签（Label）](Labels-zh-CN)。

[首页](Home-zh-CN) · [English](For-Agents)
