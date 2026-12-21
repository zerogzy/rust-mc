# 踩坑记录

开发中真实犯过的错误。每条写清现象、原因和正确做法。新的记在最后，同时在 `docs/lessons-summary.md` 的对应分组加一行要点。

本文件不自动加载，CLAUDE.md 只加载要点文件。

## 2026-12-16 方块导出漏了要查标签的状态

- 现象：方块的"会窒息"判断导出错了，有的方块在游戏里表现和原版不一样。
- 原因：`tools/方块导出/Dump.java` 导出时没有加载标签（tag），原版里凡是要查标签才能算出来的方块属性，导出来的都是错的，而且不报错。
- 做法：导出方块属性时，先查原版源码里这个属性的判断有没有用到标签；用到的，在 `Dump.java` 里自己按标签算，不要直接调原版方法取值。导出后挑几个依赖标签的方块和原版对照。

## 2026-12-21 游戏开着时编译，exe 没有更新

- 现象：`cargo build --release` 显示成功，但跑起来还是旧版本的行为。
- 原因：客户端在跑时 Windows 锁住了 `client.exe`，链接写不进去；在共用的输出里不容易看出来。
- 做法：编译后看 `target\release\client.exe` 的修改时间，确认是刚才编出来的。不关用户开着的游戏，等用户关了再编，或者告诉用户。

## 2026-12-22 交接单被整篇改成 CRLF，diff 看不出改了什么

- 现象：`docs/交接单/科技模组交接.md` 只改了 4 行，`git diff` 显示整篇 693 行都改了。
- 原因：编辑工具在 Windows 上把整个文件的换行写成了 CRLF，仓库里原来是 LF，当时没有 `.gitattributes` 统一换行。
- 做法：仓库根目录的 `.gitattributes` 统一 `eol=lf`。提交前看 `git diff --stat`，行数和实际改动对不上时，先用 `git diff --ignore-cr-at-eol --stat` 查是不是换行变了。

## 2026-12-22 Git Bash 里找不到 cargo

- 现象：在 Bash 工具里跑 `cargo build`，后台任务报 `cargo: command not found`，但因为管道接了 `tail`，退出码是 0，看起来像编译成功了。
- 原因：cargo 在 `%USERPROFILE%\.cargo\bin`，不在 Git Bash 的 PATH 里；管道的退出码取的是最后一个命令。
- 做法：cargo 用 PowerShell 跑，或者写全路径 `$USERPROFILE/.cargo/bin/cargo.exe`。看编译结果要看输出里的 `Finished`，不能只看退出码；Bash 里接管道时加 `set -o pipefail`。
