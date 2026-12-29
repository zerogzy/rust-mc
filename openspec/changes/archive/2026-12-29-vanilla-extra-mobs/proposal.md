# 原版扩展模组：夜里的四种怪物

## Why

底层只有 8 种原版生物，群系名单里另外 46 种抽中时什么也不放，夜里没有任何危险。用户 2026-12-24、12-28 定了：底层不做的原版内容都放进一个额外模组，装上就是完整 MC，缺的生物也在里面。这是第一批：建这个模组，补玩家最常碰到的僵尸、骷髅、苦力怕、蜘蛛，和它们要的引擎框架。

## What Changes

- 新模组 `vanilla_extra`（`mods/vanilla_extra`）：本项目自己的，没有原 jar，放 `vanilla_extra.dll` 才装，默认不装。
- 模组能往 `minecraft:` 命名空间注册方块、物品、实体类型（照 NeoForge `DeferredRegister.create(注册表, 命名空间)`），名字和原版、别的模组重复时启动失败。
- 引擎补怪物要的框架，照原版 26.3：暗处生成的规则、生成完成时的装扮（`finalizeSpawn`）、远离玩家后消失、着火和日晒、射箭和箭、手里和身上的东西、爬墙、蓄力爆炸。
- `minecraft:` 命名空间的生物按官方 jar 里的战利品表掉东西。
- 四种怪物和弓、箭两样物品；外观、贴图、声音都在运行时从官方 jar 读。

## Capabilities

### New Capabilities

- `vanilla-extra`：这个模组和里面的生物。
- `monsters`：怪物用的引擎框架。

### Modified Capabilities

- `content-registry`：「模组的内容挂在自己的命名空间下」加上可以指明别的命名空间。
- `entity-types`：「注册实体类型」同上。

## Impact

- `crates/sim`（`mob/`、`hooks/`、`loot.rs`）、`crates/game`、`crates/server`（存档、同步）、`crates/client`（箭、手里的东西、着火）、`crates/modapi`、`crates/modjar`、`crates/modlist`、新 crate `mods/vanilla_extra`。
- 不装这个模组时，玩起来和现在一样。
- 存档里的生物多几个可以不写的字段，旧存档照读。联机协议版本从 46 改成 47：生物的状态多了穿戴、着火，多了箭。
- 别的 42 种放在后面几个变更里，次序见 `design.md` D10。
