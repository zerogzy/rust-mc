## Why

原版的 `attribute` 命令还没有。生物已经有属性和修饰符（mod-entity-ai），但是只认八种，基础值改不了；玩家没有属性，生命上限、移动速度、触及距离这些都是写死的数，数据包、模组想改没有地方改。

## What Changes

- 原版 26.3 的 40 种属性都认得：名字、默认值、上下限；哪种实体有哪些照原版的 `createAttributes`。
- 玩家有属性：基础值和修饰符，随存档，死了重生留基础值、丢修饰符。
- 玩家身上接上的属性真的起作用：生命上限、移动、跳、台阶、重力、摔落、触及距离、挖掘、攻击、护甲、氧气、着火时间、镜头距离等。
- 生物的基础值能改；没有某种属性的生物报错。
- `attribute` 命令：`get`、`base get|set|reset`、`modifier add|remove|value get`。
- `data get entity`、`summon` 的 NBT、存档里的 `attributes` 照原版的写法，写进去就起作用。

## Capabilities

### New Capabilities

（无）

### Modified Capabilities

- `commands-entities`：加「attribute 命令」「玩家的属性」「attributes 的 NBT」。

## Impact

- `crates/sim`：属性表、`Vitals` 上的属性、玩家移动和受伤里写死的数、`mob/attributes.rs`、`commands/cmd/attribute.rs`、`entity_nbt.rs`。
- `crates/game`：触及距离、挖掘、攻击。
- `crates/client`：镜头距离；存档带上玩家的属性。
- 没有动过属性的玩家和生物，每个数和现在一样，一位不差。
