# 布局与 Mod

你可以改变整个窗口，而不只是颜色。布局负责排列窗口；mod 负责绘制其中的面板。

请阅读[布局与 mod 指南](https://github.com/ForYouzi/apollo-app/blob/main/defaults/AGENTS.md)。Apollo 每次启动都会把同一份指南写入你的应用目录，因此人和智能体使用同一个依据。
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

Mod 可以运行程序、读取文件和使用网络。只安装你信任的代码。
见[安全与隐私](Security-and-Privacy-zh-CN)。

[首页](Home-zh-CN) · [English](Layouts-and-Mods)
