# commands-chat

## Why

用户 2026-12-26 要求把原版 26.3 的命令做全（`docs/冲刺.md`「续期」）。`cmd/mod.rs` 的 `UNDONE` 里聊天、信息和调试这一类还有 13 个名字只认开头。同时，引擎写死的 FTB Essentials 指令不看权限，几条的名字和 jar 里的不一样，`/help` 也把用不了的指令列出来；用户定过"移植版和 jar 不一致就直接改成和 jar 一样"。

## What Changes

- 新命令，语法、权限、语言键、返回值照原版：`help`、`list`、`me`、`msg`（`tell`、`w`）、`version`、`debug`、`jfr`、`compute`、`fetchprofile`、`datapack`、`perf`。从 `UNDONE` 删掉。
- `perf` 照原版只在专用服务器注册，单人游戏里没有这条命令。命令树因此多一种"只在专用服务器注册"的节点。
- 数据包有启用和停用的名单，随存档保存；停用的包里的函数、标签、结构都不读。`/reload` 照原版自动加上新放进来的包。
- 数值提供器（`context_float_provider`、`context_int_provider`）从官方 jar、模组和数据包读，`/compute` 用。
- FTB 指令的权限等级照 `ftb-essentials-neoforge-2101.1.10.jar`：2 级的要允许作弊才能用，0 级的谁都能用。名字、参数和报错照 jar：`/anvil`、`/crafting`、`/stonecutter` 改成 `/open anvil` 等；补 `/give_me_kit`、`/kit` 缺的三个子命令。
- `/help` 照原版一行一条，只列有权限的，次序是原版、FTB、模组。
- 不做：FTB 里引擎从来没有的指令（`tpa`、`nickname`、`near` 等，见 `debt.md`）；真的去联网查玩家档案；JVM 的 JFR 录制。

## Capabilities

### New Capabilities

- `commands-chat`: 聊天、信息、调试类命令，数据包的启用和停用，数值提供器，FTB 指令的权限和名字。

### Modified Capabilities

- `mod-commands`: 「聊天栏接入」里写死的指令要看权限，`/help` 一行一条、只列有权限的。

`commands-core`「允许作弊」里"引擎写死的指令不看它"这一句和本变更相反，那份规格这三天只有命令乙改，留言给命令乙。

## Impact

- `crates/sim/src/commands/`：新文件 `cmd/{chat,debug,compute,datapack,profile}.rs`、`packs.rs`（名单）、`numbers.rs`（数值提供器）、`conditions.rs`（谓词里数值提供器用得到的几种）；`Host` 多几个带默认实现的方法；`exec.rs` 多跟踪点；`tree.rs` 多"只在专用服务器"标记和用法文字。
- `crates/modjar/src/pack.rs`：包的 id、说明、版本。
- `crates/client`：`commands.rs`、`essentials.rs`；`session.rs` 读结构前先看名单；存档的命令数据多一项。
- 玩家能看到的变化：不允许作弊的世界里 `/heal`、`/fly`、`/god`、`/kit` 等用不了；三个随身界面的指令换了名字；`/help` 变成一行一条。
- 存档：`world.json` 的命令数据多数据包名单，没有的旧存档当作全部启用。
