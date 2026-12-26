# 提案：vanilla-livestock

## Why

用户 2026-12-26 定：底层里不是原版 26.3 的内容和玩法移出去，搬出来的默认不装，不装时就是原版。`old-mods-off` 留下了两个没管的：农夫琐事2 和 Better Animals Plus。它们和原版动物的代码写在一起，所以默认的游戏里牛会躲人、空桶挤不出奶、扔鸡蛋孵不出小鸡、耕地长杂草，野外还有鹿、熊、老鼠。

这个变更把两个模组也交给模组列表管，没装时这些地方走原版的写法。

## What Changes

- 两个模组登记进模组列表，默认不装。没装时：它们的动物不生成、查不到，方块、物品、刷怪蛋、配方都没有。
- 没装农夫琐事2 时照原版：
  - 牛猪羊鸡不躲人、不会饿、不用养熟；空桶右键成年牛得到奶桶；一胎一只；
  - 鸡每 6000～12000 刻掉一个鸡蛋，扔出去的蛋八分之一孵出小鸡；
  - 骨粉能一直催到熟，收获没有额外奖励，耕地不长杂草；
  - 堆肥桶出骨粉；潜行右键不把桶和蛋摆到地上；奶桶一口喝完，不顶饿；蜂箱不用喂。
- 没装屠宰工艺时，小牛 24000 刻长大，不生双胞胎。
- **BREAKING**：旧存档里两个模组的动物、方块、物品，不装时读不出来；养熟的牛猪羊鸡变回普通的。

## Capabilities

### New Capabilities

- `vanilla-livestock`：没装动物和农场模组时，动物、蛋、庄稼、堆肥照原版。

### Modified Capabilities

- `mod-loading`：「还写在引擎里的老模组默认不装」不再把这两个排除在外。

## Impact

- `crates/world`（`old.rs`、`blocks.rs`、`farm.rs`）、`crates/sim`（`mob/`、`farm.rs`、`uses.rs`、`vitals.rs`、`rules.rs`）、`crates/client/src/gui/screen.rs`、`crates/modlist`。
- 单元测试、别的场景测试照旧是全装着的，断言不变；没装时的样子由新的测试程序 `sim/tests/vanilla_livestock.rs` 守。
- 不含模型：牛猪羊鸡狼狐猫用的还是 Better Animal Models 的模型和贴图，下一个变更换回原版。
