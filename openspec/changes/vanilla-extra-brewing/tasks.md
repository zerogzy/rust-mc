# 任务

每组先写场景测试（子代理照规格写），再写实现和单元测试，相关测试通过后提交，接着做下一组。测试在 GitHub 的 CI 上跑（推 `change/vanilla-extra-brewing-ci`），本机只 `cargo check`。审查记录写进 `review.md`。没有标“需用户”的任务。

## 1. 模组接口（container-rules、official-recipe-folders）

- [x] 1.1 写接口：`BlockEntityType::with_menu`、`MenuSlot::on_take`、`MoveTo::then_stop`、`Registrar::official_recipes`、`modjar::list_official`。验证：`cargo check --workspace --all-targets` 通过。
- [x] 1.2 子代理写场景测试（`crates/sim`、`crates/game` 的 `tests/scenario`，测试用的方块放 `crates/modtest`；读官方 jar 的放 `mods/vanilla_extra`）。验证：能编译，因为没有实现而失败。
- [x] 1.3 实现。改格子规矩的入参之前先搜出所有调用方（`may_place`、`drags`、`quick_ranges`、`move_to`、`swap`）。验证：CI 上 `sim`、`game`、`client`、`modjar` 和带菜单的模组测试全过，提交。

## 2. 酿造（vanilla-extra-brewing 除界面）

- [x] 2.1 子代理写场景测试 `mods/vanilla_extra/tests/scenario/brewing.rs`、`nether_wart.rs`。验证：能编译，因为没有实现而失败。
- [x] 2.2 实现配方、方块实体、菜单、漏斗、比较器、进度触发、事件 1035、掉落。单元测试：配方按材料分组、燃料条和进度的取整。验证：CI 通过，提交。
- [x] 2.3 实现地狱疣。验证：CI 通过，提交。
- [x] 2.4 源码对照：只读子代理拿 `BrewingStandBlockEntity`、`BrewingStandMenu`、`BrewingStandBlock`、`NetherWartBlock` 逐个方法对照。验证：`review.md` 里有意见和处理。

- [x] 2.5 登记缺的九样材料、`BlockProps::full_support`、原版物品页 `natural_blocks`，子代理补场景测试。验证：CI 通过，提交。

## 3. 界面和联机

- [x] 3.1 实现界面。子代理写客户端场景测试（两个客户端看同一个酿造台）。验证：CI 通过，提交。

## 4. 收尾

- [x] 4.1 逐样查实酿造材料从哪来，填 `debt.md` 的表，贴到留言板。
- [ ] 4.2 先写下原版该显示什么，再截图：酿造台的四种瓶子样子、界面空的、酿的时候连拍 8 帧、酿好；地狱疣四段；白天夜里；单人默认走法和专用服务器各一遍。验证：逐条核对写进 `review.md`。
- [ ] 4.3 跑分：200 个正在酿的酿造台，每刻的时间；空世界改前改后。验证：数字写进 `review.md`。
- [ ] 4.4 功能审查、稳定性能审查各一个只读子代理，范围是提案提交到 HEAD。验证：本轮没有采纳的意见，或者采纳的都不改实现。
- [ ] 4.5 合最新的 main，全量测试（CI 两个 job、本机那一半）。验证：两半都在同一个提交上通过。
- [ ] 4.6 归档，合回 main，在留言板上写提交号。验证：main 的 CI 编译通过。
