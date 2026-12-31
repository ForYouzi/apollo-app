# 布局与 Mod

你可以改变整个窗口，而不只是颜色。布局负责排列窗口；mod 负责绘制其中的面板。

请阅读[布局与 mod 指南](https://github.com/apollo-dev-tools/apollo-app/blob/main/defaults/AGENTS.md)。Apollo 每次启动都会把同一份指南写入你的应用目录，因此人和智能体使用同一个依据。
它涵盖布局、设置、按键、浮层、mod 代码和应用 API。

要实时获取文件夹的变化，`watchFolder(path)` 返回一个可以 await 的 promise，并带有
`cancel()`。保留这个 promise，在不再显示该文件夹时取消它；
它会以 `[]` 完成并释放这次调用，不会停止其他 mod 的监视。

已安装指南旁边生成的 `apollo.d.ts` 和 `gpui-kit.d.ts` 描述了你所用版本的完整 API。

字体、颜色和声音先从 Settings 改起。
要做更深入的更改，先在命令面板中复制一个内置布局或 mod，再编辑副本。
内置文件会在启动时更新；个人副本不会。
Mod 可以在 `mod.json` 中用 `palette` 列表向命令面板添加自己的条目。
保存即重新加载。即使旧画面看起来正常，也要检查有没有错误。

```sh
apollo-app check ~/.config/apollo-app/mods/my-panel
apollo-app status
```

该检查会加载一个 mod 并渲染一次。它不能代替在窗口中查看结果。

## 事件触发的命令

Mod 可以在发生某件事时运行命令，例如智能体需要你时，或打开标签页时。没有打开窗口时也有效。
在 mod 的文件夹中放一个 `apollo-plugin.toml` 文件：

```toml
[[events]]
on = "pane.agent_status_changed"
command = ["sh", "-c", "echo $APOLLO_PANE_ID >> $APOLLO_PLUGIN_STATE_DIR/log"]
```

Apollo TUI 的插件使用同样的文件。[Hooks](https://github.com/apollo-dev-tools/apollo-core/wiki/Hooks-zh-CN) 页面列出了所有事件，以及命令会得到什么。

```sh
apollo-app do hooks.list
apollo-app do hooks.runs
```

第一条列出每个命令。第二条说明它们做了什么：各自如何结束，写出了什么。
命令只会得知这台计算机上发生的事。即使 Apollo TUI 也打开着，它也只运行一次。
卸载 Apollo 时，请先删除该 mod。它的命令在 apollo-core 中运行，而 apollo-core 会保留。

## 来自 GitHub 的 mod

```sh
apollo-app mod install owner/repo
apollo-app mod install owner/repo/mods/clock@v1.2
apollo-app mod list
apollo-app mod update
apollo-app mod remove clock
```

Mod 是一个含有 `main.js` 的文件夹。它可以是整个仓库、仓库 `mods/` 中唯一的文件夹，或者你指定的文件夹。
`@` 后面是标签、分支或提交。不写时使用默认分支。这需要 `git`。

- Apollo 会显示提交、文件，以及代码中提到的能力，例如运行程序或使用网络，然后询问你。脚本可以用 `--yes` 回答。
- 你的回答只针对一个提交。`update` 会显示此后更改了什么，并再次询问。
- Mod 生效之前，`apollo-app check` 会加载它一次。在这次检查中，它不能启动程序、使用网络或写入文件。其他内容都不会运行。
- 你改过的 mod 不会被更新或删除。要使用新版本，请重命名你的文件夹，再重新安装该 mod。
- 更新 mod 时，其中你自己的 `jsconfig.json` 会保留。只要它还在，该 mod 就不会被删除。
- 你指定的标签或提交保持不变。要换成另一个，请用它重新安装该 mod。

Apollo 拒绝链接、离开文件夹的路径、超过 4 MB 的文件和超过 16 MB 的 mod。隐藏文件不会被安装。
它不会把 mod 的 `keys.json` 中的按键加入你的按键，也不会安装布局。

Mod 可以运行程序、读取文件和使用网络。只安装你信任的代码。
见[安全与隐私](Security-and-Privacy-zh-CN)。

[首页](Home-zh-CN) · [English](Layouts-and-Mods)
