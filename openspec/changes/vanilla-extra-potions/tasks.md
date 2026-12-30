# 任务

每组是一个功能，组内先写场景测试，再写实现和单元测试，单项测试通过后一起提交，接着做下一组。审查记录写进本目录的 `review.md`。没有标“需用户”的任务。本机编译都经过 `cargo-slot.ps1`。

## 1. 药水内容和瞬时效果（potion-contents）

- [x] 1.1 写接口：`sim::alchemy`（`Potion`、`PotionContents`、`Registrar::potion`）、`MobEffect` 的瞬时两个方法、`ItemBehaviour::name` / `creative_stacks`、`ItemCtx::stack`、`modapi` 导出。验证：`cargo check --workspace --all-targets` 通过。
- [x] 1.2 子代理照 `specs/potion-contents` 写场景测试 `crates/sim/tests/scenario/potion_contents.rs`，测试模组登记药水的放 `crates/modtest`；「从标签里抽」「亡灵反过来」要用 `minecraft:` 的药水和僵尸，放 `mods/vanilla_extra/tests/scenario/potions.rs`。验证：能编译，因为没有实现而失败。
- [x] 1.3 实现：登记和冻结、`potion_contents` 的读写和 `check`、颜色、瞬时效果、`mob_effect` 用当前命名空间、`/effect` 找 `minecraft:` 的登记效果、`set_potion` 和 `set_random_potion`、名字和物品栏的接口。单元测试：颜色的整数平均、三种写法、写坏的内容报错不崩。验证：`cargo test -p sim --lib`、`cargo test -p sim --test scenario -- potion_contents::` 通过。
- [x] 1.4 提交前自查：每个场景都有测试、注释写明对应；`git diff` 里没有删改断言；存档一条（认不出的药水不丢）有测试。验证：问题已改，`cargo test -p sim` 通过后提交。
- [x] 1.5 源码对照：只读子代理拿这一组的提交和 `Potion.java`、`PotionContents.java`、`HealOrHarmMobEffect.java`、`SetPotionFunction.java`、`SetRandomPotionFunction.java` 逐个方法对照。验证：`review.md` 里有意见和处理。

## 2. 药水物品（vanilla-extra-potions）

- [x] 2.1 写接口：`mods/vanilla_extra/src/potions.rs` 的 `register`，`sim::item::water_bottle` / `is_water_bottle`。验证：编译通过。
- [x] 2.2 子代理照 `specs/vanilla-extra-potions` 写场景测试 `mods/vanilla_extra/tests/scenario/potions.rs`；「画出来的颜色」放端到端（3.1），「联机」放 `crates/client/src/scenario_vanilla_extra.rs`，46 种药水的对照表从 `Potions.java` 抄。验证：能编译，因为没有实现而失败。
- [x] 2.3 实现：46 种药水、六种效果、四种物品、喝、名字和提示、玻璃瓶和炼药锅、浇土、创造物品栏、着色；三个用农夫琐事 2 水瓶的模组认原版水瓶。验证：`cargo test -p vanilla_extra --test scenario -- potions::` 全过，三个模组自己的测试全过。
- [x] 2.4 提交前自查，同 1.4。验证：`cargo test -p vanilla_extra`、`-p sim`、`-p game`、`-p client` 通过后提交。
- [x] 2.5 源码对照：`Potions.java`、`PotionItem.java`、`BottleItem.java`、`TippedArrowItem.java`、`CauldronInteractions.java`、`MobEffects.java`、`CreativeModeTabs.java`。验证：`review.md` 里有意见和处理。

## 3. 收尾

- [x] 3.0 规划会话 12-30 加的：五种酿造材料（和村民分好了工）；兼容桥里的水瓶。验证：`potions::ingredients`、`gear_is_craftable`；`scenario_compat_bridge_items` 里装着和不装原版扩展模组各一次。
- [x] 3.1 截图（`--ui-test script:`，脚本试玩加上移鼠标、点击、滚轮三种步子）：物品栏里的四种物品、手里的药水（第一人称、第三人称）、提示文字、喝的动作连拍 8 帧、创造模式物品栏的食物页。验证：先写下原版该显示什么，再逐条核对，写进 `review.md`；单人和专用服务器各一遍。
- [x] 3.2 送审前的场景对照表写进 `review.md`；功能审查、稳定性能审查各一个只读子代理，范围是提案提交到 HEAD。验证：本轮没有采纳的意见，或者采纳的都不改实现。
- [ ] 3.3 合最新的 main，全量测试（CI 两个 job、本机那一半）。验证：两半都在同一个提交上通过。
- [ ] 3.4 归档，合回 main，在留言板上写提交号。验证：main 的 CI 编译通过。
