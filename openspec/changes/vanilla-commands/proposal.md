# Proposal

## Why

引擎只有写死的指令和模组注册的指令，没有原版命令，也没有函数文件。用户定了原版命令后续要做（内容取舍里去掉的不算在底层里，命令是底层的一部分），数据包也要支持。大量数据包只靠函数文件工作：每刻跑一个函数，用记分板和命令存储记状态，用 `execute` 找方块和实体。没有这套东西，这类数据包一个也跑不了。

这是第四波的变更之一，只做第一步：命令树、`execute`、选择器、记分板、标签、命令存储、函数文件，以及作用在引擎已有东西上的命令。

## What Changes

- 原版命令，照 26.3 的 Brigadier 命令树和执行队列：字面量、参数、重定向、分叉、权限等级、补全、报错位置。
- `execute` 的全部子命令能解析；引擎有对应东西的能执行。
- 目标选择器带条件；`nbt`、`advancements`、`predicate`、`team` 只解析。
- 记分板、实体标签、命令存储，随存档保存。
- 作用在引擎已有东西上的命令：`give`、`clear`、`tp`、`setblock`、`fill`、`summon`、`kill`、`time`、`weather`、`gamemode`、`effect`、`particle`、`playsound`、`say`、`tellraw`、`title`、`random`。
- 函数文件：从世界存档目录的 `datapacks/` 和模组 jar 的 `data/` 读；函数标签（`#minecraft:load`、`#minecraft:tick`）、宏、`return`、`schedule`、`reload`。
- 原版有、引擎还没有的内容（展示实体、物品数据组件、实体和方块的 NBT、`loot`、`item`、`advancement` 等）解析得过，列为“缺”：读函数文件时每个函数写一条警告，执行到时报错。
- 聊天栏接上原版命令：写死的优先，再是模组的，最后是原版的。
- 试点：数据包 Factory Mechanics 1.0.1 的 196 个函数文件全部解析得过，并列出每个文件缺什么。它还跑不起来，要等后面的变更。

不做的见 design.md 的 Non-Goals。

## Capabilities

### New Capabilities

- `commands-core`：命令树、`execute`、选择器、坐标、NBT 文字和路径、命令存储、记分板、实体标签、作用在世界和玩家上的命令、缺的内容、聊天栏接入、存档。
- `commands-functions`：数据包、函数文件、函数标签、宏、`return`、`schedule`、每刻执行、缺口清单。

### Modified Capabilities

（没有。`mod-commands` 的聊天栏接入照旧成立：写死的、模组的指令排在前面，都不认识的照样显示 `command.unknown.command`。）

## Impact

- `crates/sim`：新目录 `src/commands/`，`lib.rs` 加一行；`hooks/command.rs` 的读取器和错误类型放宽可见性给新代码用。新数据 `data/vanilla_ids.txt`（原版的 id 清单）。
- `crates/modjar`：新文件 `src/pack.rs`，读目录或 zip 的数据包。
- `crates/modtest`：新文件 `src/commandhost.rs`，测试用的命令宿主。
- `crates/client`：新文件 `src/vanilla_commands.rs`（宿主、存档、标题）；`commands.rs`、`camera.rs`、`session.rs`、`main.rs` 加必要的几行。
- `tools/`：新目录 `命令导出/`，导出 id 清单的脚本。`tools/ci/test.ps1` 的本机清单加试点那个测试。
- 存档：`world.json` 多一项 `commands`，没有它的旧存档照常读。
