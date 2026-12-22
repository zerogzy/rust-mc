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

## 2026-12-22 客户端跑分退出时写了用户的光影预设

- 现象：跑 `client.exe --offscreen --bench 30` 测改前改后数字，跑完发现 `run\presets\上次.json` 的修改时间变成了跑分结束的那一刻。用户明确说过 `run/presets/` 不能碰。
- 原因：自动运行（跑分、自测、屏幕外）不读写设置和存档，但 `exiting` 里"退出时自动保存光影设置"只看有没有传 `--preset`，自动运行也会写 `上次.json`。启动时读的也是这个文件，所以多半是原样写回去的，但没有改前的副本，没法证明内容没变。
- 做法：跑客户端（跑分、截图自测）一律带 `--preset 上次`（或者别的已有预设名）。传了 `--preset` 就只读不写。跑之前、跑之后各看一次 `run\presets\` 里文件的修改时间，确认没变。
- 已修好：提交 `0461716`（`fix/automated-preset-write`）起，自动运行退出时不再写 `上次.json`。跑分仍然要带 `--preset`，用来固定光影负载，前后的数字才能比。

## 2026-12-22 用 worktree 编的 main 客户端，跑分条件和仓库里的不一样

- 现象：拿 `git worktree` 检出 main、编出来的 release 客户端做对照，跑出 2380 fps，是分支版的 4 倍；把 exe 复制到仓库的 `target\release` 下再跑，结果还是一样。
- 原因：`crates/client/src/paths.rs` 的根目录用的是编译时的 `CARGO_MANIFEST_DIR`，和 exe 放在哪、从哪个目录启动都无关。worktree 编出来的版本，`run\`、`shaders\`、`rules\` 都去 worktree 里找。那里没有用户的 `run\presets\上次.json`，用的是默认光影，画面负载不一样。
- 做法：对照客户端时，把要用的预设复制到 worktree 的 `run\presets\` 下，两边都带同一个 `--preset <名字>`。跑完对一下输出里的「分段 GPU ms」（特别是光影那一段），确认两边负载一样，再比帧数。
