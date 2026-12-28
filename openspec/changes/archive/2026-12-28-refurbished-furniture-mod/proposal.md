# 重制版家具（Refurbished Furniture）搬成模组

## Why

家具不是原版的东西，两百多种方块、供电、厨房、工作站、邮箱、电视和电脑都写死在引擎里：方块表、规则、放置、红石、每刻、玩家的弹跳、方块实体、网络、存档、界面到处按"是不是家具"分支。用户 2026-12-26 定了底层里不是原版的都搬成模组。

## What Changes

- 新模组 `mods/refurbished_furniture`（id 照原模组 jar）：方块、物品、外观、声音、配方、供电、厨房、水、工作站、邮件、电视、门垫、电脑和扳手的画面都搬进去，默认不装，玩起来和搬之前一样。
- 模组接口补几个口子：方块让人坐、站在方块上起跳和落地弹多高、方块当重力方块掉落、模组在方块上量玩家和生物的碰撞箱让它挨打；客户端在方块实体上画半透明的水和按路径取的贴图。
- 引擎去掉只有家具用的种类、`TagKind::Mat`、`Do` 里家具的几样、家具的界面和 `Event` 里家具的几样。方块实体里那份通用数据（`Home`）食物和科技模组还在用，改名留在引擎里，等它们搬走再去掉。
- **BREAKING**：旧存档里的家具读不出来（开发阶段允许）；联机协议去掉家具的界面动作，协议版本加一。

## Capabilities

### New Capabilities

- `refurbished-furniture`：装上以后的家具、供电、厨房、邮件和电脑。
- `mod-block-physics`：模组方块让人坐、弹人、自己掉落。

### Modified Capabilities

- `net-screens`、`net-computers`：家具的几条搬进 `refurbished-furniture`，留下的场景改用沉浸工程的机器。
- `net-id-tables`、`block-entity-sync`：拿门垫、抽屉举例的改成别的。

## Impact

- `crates/sim`（`furniture`、`level`、`place`、`player`、`redstone`、`uses`、`relocate`、`rules`）、`crates/world`（`furniture`、`blocks`、`visual`、`old`）、`crates/assets`、`crates/game`（`ui`、`interact`、`menu`、`body`、`stored`）、`crates/server`（`stack`、`sync/block_entity`、`world/save`）、`crates/client`（`home`、`gui`、`fx`、`live`）、`crates/protocol`、`crates/modapi`、`crates/modlist`、`crates/jvmbridge` 的测试、`tools/家具导出`。
