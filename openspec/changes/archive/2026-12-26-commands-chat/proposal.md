# commands-chat

## Why

用户 2026-12-26 要求把原版 26.3 的命令做全（`docs/冲刺.md`「续期」），又定了"指令方面，废弃以前的规则，都要遵循原版"。`cmd/mod.rs` 的 `UNDONE` 里聊天、信息和调试这一类还有 13 个名字只认开头；`/help` 把指令名挤成一行，玩家死着时除了它什么都不执行，都和原版不一样。

## What Changes

- 新命令，语法、权限、语言键、返回值照原版：`help`、`list`、`me`、`msg`（`tell`、`w`）、`version`、`debug`、`jfr`、`compute`、`fetchprofile`、`datapack`、`perf`。从 `UNDONE` 删掉。
- `perf` 照原版只在专用服务器注册，单人游戏里没有这条命令。命令树因此有两棵。
- 数据包有启用和停用的名单，随存档保存；停用的包里的函数、标签、数值提供器、结构都不读。`/reload` 照原版自动加上新放进来的包。
- 数值提供器（`context_float_provider`、`context_int_provider`）从官方 jar、模组和数据包读，`/compute` 用。
- `/help` 照原版一行一条，次序是原版、FTB、模组；原版和模组的只列有权限的。玩家死着时指令照常执行。
- 聊天栏里比聊天栏宽的一行照原版折成几行（`/help` 里长的用法原来画到外面去了）。
- 不做：写死的 FTB Essentials 指令照旧不看权限——用户 2026-12-26 定了把它们搬出底层、做成 `mods/` 下的模组，权限在那个变更里照 jar 做；真的去联网查玩家档案；JVM 的 JFR 录制。

## Capabilities

### New Capabilities

- `commands-chat`: 聊天、信息、调试类命令，数据包的启用和停用，数值提供器。

### Modified Capabilities

- `mod-commands`: 「聊天栏接入」换成「聊天栏执行指令」：`/help` 一行一条，玩家死着时照常执行。
- `game-authority`: 「命令由权威一侧执行」：玩家死着时照常执行。

## Impact

- `crates/sim/src/commands/`：新文件 `cmd/{chat,debug,compute,datapack,profile}.rs`、`packs.rs`（名单）、`numbers.rs`（数值提供器）、`conditions.rs`（谓词里数值提供器用得到的几种）、`usage.rs`（用法文字）、`trace.rs`（函数跟踪文件）；`Host` 多几个带默认实现的方法；`exec.rs` 多跟踪点。
- `crates/game`：`command.rs`（宿主的新方法、死着时照常执行）、`cmd.rs`。
- `crates/client`：`session.rs` 读结构前先看名单；存档的命令数据多一项。
- 玩家能看到的变化：`/help` 变成一行一条；死着时能发指令。
- 存档：`world.json` 的命令数据多数据包名单，没有的旧存档当作全部启用。
