# 踩坑要点

`docs/lessons.md` 里每条记录的一行要点，由 CLAUDE.md 自动加载。完整的现象、原因和做法按关键词去 `docs/lessons.md` 里找。写到相关的代码，或者只看要点拿不准怎么做时，先读那条完整记录。

## 工具和环境

- cargo 用 PowerShell 跑或写全路径（Git Bash 的 PATH 里没有）；看编译结果找 `Finished`，Bash 管道加 `set -o pipefail`。
- 编译后看 `client.exe` 的修改时间，游戏开着时链接写不进去。
- 提交前看 `git diff --stat`，行数对不上先查是不是换行变成了 CRLF。
- 跑客户端（跑分、截图自测）一律带 `--preset 上次`，不带的话退出时会写 `run\presets\上次.json`；跑前跑后看修改时间。
- 用 worktree 编的客户端，`run\`、`shaders\` 按编译时的源码目录找；对照时把预设复制过去、两边带同一个 `--preset`，先比「分段 GPU ms」确认负载一样。

## 原版和模组数据

- 导出方块属性前先查原版判断有没有用到标签；用到的在 `Dump.java` 里自己按标签算，导出后和原版对照。
