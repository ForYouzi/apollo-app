# 构建

错误报告、mod API 请求和代码贡献，见[贡献指南](https://github.com/apollo-dev-tools/apollo-app/blob/main/CONTRIBUTING.md)。

克隆仓库时要包含子模块。使用 Rust 1.101.0 和 Zig 0.16.0，即 [CI](https://github.com/apollo-dev-tools/apollo-app/blob/main/.github/workflows/ci.yml) 使用的版本。
Linux 需要该工作流中列出的开发包。

```sh
git clone --recurse-submodules https://github.com/apollo-dev-tools/apollo-app.git
cd apollo-app
just build
just test
just install
```

安装 [just](https://github.com/casey/just) 以使用这些命令，安装 [Bun](https://bun.sh) 以运行脚本和 API 测试。`just test` 会安装锁定版本的脚本依赖。
平台安装程序会构建发布版本，并把应用添加到你的桌面。
在 Linux 上它链接到这个检出目录，因此请保留该目录的位置。
退出并重新打开 Apollo 即可使用新构建。

## 文档

`wiki/` 文件夹就是文档。推送到 `main` 会把它发布到 [GitHub wiki](https://github.com/apollo-dev-tools/apollo-app/wiki)。
页面之间用页面名称互相链接，例如 `[使用](Usage-zh-CN)`。
每个页面都有英文版（`Usage.md`）和简体中文版（`Usage-zh-CN.md`），两者一起修改，并在侧边栏中各列出一次。

检查需要 [Bun](https://bun.sh)：`just docs-check` 检查生成的[命令](Commands-zh-CN)页面、每个页面的两种语言，以及 `README.md` 和 `wiki/` 中的每个命令行示例；`just docs-generate` 根据 `src/commands.rs` 刷新[命令](Commands-zh-CN)，中文说明来自 `scripts/commands-zh-CN.json`。

## 基准测试

要在 Windows、Linux 或 macOS 上比较绘制方面的改动，请对每个构建运行相同的固定工作负载：

```sh
python scripts/bench.py --bin <app executable> --set spinners --seconds 20
```

运行器要求 PATH 中有 `apc`，并使用运行该脚本的 Python 可执行文件。它会打印一个独立的产物文件夹，其中有运行设置、计数器和结果，然后停止它私有的应用、终端和 core。

- 每组测试都使用 Python 测试程序；默认组中还有一个像智能体的整个屏幕那样绘制的程序。
- `--only spinners` 只测量安静的原生旋转指示器场景。
- `--set titles` 在主布局上运行八个智能体，它们的标题在前缀之后旋转（`π ⠹ task`）。

保持窗口可见、显示器唤醒，并在相同的窗口活动状态和显示设置下比较；非活动窗口的绘制频率可能较低。Windows 会在每个测量边界记录可见性、前台活动和显示器 Hz；其他平台把这些观察值标记为不可用。可见性不能说明窗口是否被遮挡。

绘制次数是窗口的渲染调用次数。从渲染到绘制的耗时在场景收尾、后端绘制、上传和呈现之前停止计时；它与操作系统的进程 CPU 时间是分开的。两者都不衡量实际呈现，也不衡量 FPS HUD 推算出的 MAX FPS。

`python scripts/bench_compare.py ghostty --root <artifact folder>` 复用一次运行中的模拟智能体，用于 macOS 比较。基准测试的检查：`python -m unittest discover -s scripts -p test_bench.py`。

## 发布

见 [AGENTS.md](https://github.com/apollo-dev-tools/apollo-app/blob/main/AGENTS.md#releases) 中的 "Releases"：更新版本号，确认 mod API，然后在 CI 已通过的 `main` 提交上推送 `v<version>` 标签。

[首页](Home-zh-CN) · [English](Building)
