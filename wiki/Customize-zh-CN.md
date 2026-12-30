# 自定义

打开命令面板，按名称查找操作。Ctrl+Shift+P 显示每个命令及其按键（macOS 上是 Cmd+Shift+P）。
打开 **Settings** 更改字体、颜色、声音和其他偏好。

**Settings → Look** 还可以调整终端行高、单元格宽度和滚动速度。默认都是 100%；布局可以用 `terminal_line_height`（0.8–2）、`terminal_cell_width`（0.8–2）和 `terminal_scroll_speed`（0.1–5）覆盖它们。

Apollo 自己的文字（面板、菜单、对话框、链接预览）使用界面字体，分为三种大小。**Settings → Look** 可以设置每一种，范围是 70% 到 150%：

| 设置 | `settings.json` 中的名称 | 默认值 | 用于 |
| --- | --- | --- | --- |
| Normal text | `ui_text_normal` | 100% | 空间、智能体、标签页和文件的名称、菜单、按钮、命令面板和你输入的内容 |
| Small text | `ui_text_small` | 正常文字的 100% | 分区标题、文件夹和分支、智能体状态、数量、按键、提示、消息和链接预览 |
| Big text | `ui_text_big` | 正常文字的 100% | 页面和对话框的标题，例如 Settings、Add a machine 和 Keybinds |

小字和大字跟随正常文字：把正常文字调大，三种都会变大。在 `settings.json` 中，90% 写作 `0.9`。

布局可以覆盖它们。终端、差异和文件查看器保持终端的字体和大小。缩放会改变所有内容。

要显示从右到左的终端文字，在 `settings.json` 中设置 `"terminal_rtl": true`。默认关闭。

## 只在文件中的设置

这些设置在 **Settings** 中没有对应的控件。把它们写进 `~/.config/apollo-app/settings.json`：

```json
{
  "notifications": "off",
  "sounds": { "off_for": ["codex"] },
  "start_folder": "~/code",
  "history_mb": 50
}
```

| 设置 | 作用 | 不设置时 |
| --- | --- | --- |
| `"notifications": "off"` | 智能体需要你或完成时不显示通知。声音仍会播放，关于应用本身的消息仍会显示 | 在 Apollo 中显示 |
| `sounds` 中的 `off_for` | 这些种类的智能体不发出声音，使用它们在 `programs.json` 中的名称，例如 `claude` 或 `codex` | 每个智能体都会发出声音 |
| `start_folder` | 新空间、标签页或拆分从哪里开始。`"~"` 是你的主目录，在其他机器上是那台机器的主目录。文件夹不存在时使用主目录 | 聚焦终端所在的文件夹 |
| `history_mb` | 每个终端保留多少历史，0 到 1024 MB。只对更改之后启动的终端有效，每个终端最多占用这么多内存 | apollo-core 中为 5 MB，或它自己的设置；窗口中最多 10,000 行 |

在 **Settings → Alerts** 中选择 **In-app** 或 **System** 会取代 `"off"`。
如果文件中有错误，`apollo-app check-settings` 会说明。

## 布局与主题

**布局**（layout）决定窗口的排列。内置布局有 Apollo 和 Terminals。每个布局各自保留浅色和深色主题。

**Mod** 是小型 JavaScript 程序，负责绘制窗口的面板、菜单和对话框。见[布局与 Mod](Layouts-and-Mods-zh-CN)。

更改内置布局或 mod 的结构或代码之前，先复制一份。你的副本始终归你；Apollo 启动时会更新内置的那些。
保存个人布局、mod 或按键文件后，窗口会重新加载它。
如果改坏了，窗口会保留上一个可用的版本并报告错误。

## 按键

在 `keys.json` 中更改任意按键；格式见 mod 指南的[按键一节](https://github.com/ForYouzi/apollo-app/blob/main/defaults/AGENTS.md#keys-keysjson)，其中包括用 JSON 对象写出带名称和类型的命令参数。
[命令参考](Commands-zh-CN)列出了可以绑定的每个命令。

[首页](Home-zh-CN) · [English](Customize)
