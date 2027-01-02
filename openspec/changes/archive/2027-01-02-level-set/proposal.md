# 提案

## Why

原版 26.3 的一个服务器有几个世界（维度）同时在走，下界、末地和以后的物理模组都要靠它。`level-identity` 让世界知道自己是哪个维度，但是一局游戏里还是只放得下一个世界，存档目录里也只有一个世界的位置。

## What Changes

- 数据包和模组 jar 的 `data/<命名空间>/dimension/*.json`、`dimension_type/*.json` 声明的维度，开世界时都建出来；世界预设和存档里记着的也算。次序和取舍照 26.3 `WorldDimensions.bake`。
- 几个世界每刻轮流走，各有各的方块、生物、掉落物、计划刻、世界边界和强制加载。时间、天气、游戏规则、难度、刻速整个服务器一份。没人、也没有强制加载的世界，300 刻以后生物和方块实体停下，照 `ServerLevel.tick`。
- `LevelLoad`、`LevelSave`、`LevelUnload`、`LevelPre`、`LevelPost`、`LevelTick` 每个世界各触发一次。
- **BREAKING**：存档换成 26.3 的目录，每个维度在 `dimensions/<命名空间>/<路径>/`，主世界也是。存档版本是 4。以前的世界打不开：世界列表和报错写明是旧格式，文件一个也不动。不写转换（用户 2026-12-25 定：开发阶段旧存档可以不能用）。
- 噪声生成器和超平坦按每个世界自己的设置建，读过的数据不再只记一份。
- 世界里可以划出一片不归生成器管的区块（以后放 Sable 的飞船）：生成器不碰它，只有点名要的才加载，改动照常存。
- 停下来、关掉的世界里，方块电脑也关掉。

不做的：玩家去别的维度（`level-switch`）、实体过去（`entity-travel`）、命令选维度（`level-commands`）、Java 那边的几个世界（`level-mods`）、下界和末地的内容（内容那条线）。所以这一步做完，玩家还只能待在主世界，别的世界靠强制加载走。

## Capabilities

### New Capabilities

- `level-set`: 一局游戏里有哪些世界、怎么轮流走、哪些东西共用、什么时候触发世界事件。
- `level-storage`: 几个世界的存档放在哪、旧格式的世界怎么拒绝。
- `reserved-chunks`: 世界里不归生成器管的一片区块。

### Modified Capabilities

- `block-entity`: 「格子里的东西随存档」不再保证存档版本号不变、旧存档读得出来。
- `content-registry`: 「存档写全名」的版本改成 4；去掉「旧存档能读」。
- `game-authority`: 去掉「存档不变」。
- `world-generator`: 「存档记生成器」去掉旧存档的说法，场景留着。

## Impact

- `crates/server/src/world/`（存档、开世界）、`dedicated/level.rs`；`crates/game`（`state.rs`、`tick.rs`、`step.rs`）；`crates/sim`（`level.rs`、`weather.rs`、`mob/mod.rs`）；`crates/world`（`generator.rs`、`vanilla.rs`、`chunks.rs`、`dimension.rs`）；`mods/cc_system_devices`；`crates/jvmbridge/src/event.rs`（只听主世界的加载、保存、卸载）。
- 直接读写 `world.json`、`regions/` 的场景测试要换路径，断言不变。
- 协议不变，不加版本号。
- 只有一个世界时每刻的耗时不变（基准在 4% 的布局波动以内）。
