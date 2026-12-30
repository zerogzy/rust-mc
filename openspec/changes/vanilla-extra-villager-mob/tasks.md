# 任务

每组做一个功能：先定接口，派子代理只看规格和接口写场景测试，再写实现和单元测试，单项测试过了一起提交。审查记录写在 `review.md`。没有要用户动手的任务。

## 1. 掷交易

- [x] 1.0 先读 `docs/review-and-testing.md`「审查循环」的必查项。验证：`review.md` 里列出和这个变更有关的几条。
- [x] 1.1 D1～D4：`sim::trading`、`commands/loot/trade.rs`、实体组件、`roll_offers`。验证：`cargo test -p sim --lib -- trading::` 全过。
- [x] 1.2 `mods/vanilla_extra/tests/scenario/villager_trades_jar.rs`。验证：`cargo test -p vanilla_extra --test scenario -- villager_trades_jar::` 全过。
- [x] 1.3 源码对照（只读子代理）：`item/trading/` 五个类、两个附魔函数。验证：写进 `review.md`。

## 2. 引擎补的几样

- [x] 2.1 D7 睡床：场景测试和实现。验证：睡下、起来、床的 `occupied`、存盘的测试通过。
- [x] 2.2 D8 捡东西：场景测试和实现。验证：捡、规则关着不捡的测试通过。
- [x] 2.3 提交后量 `bench_hooks` 的生物几项。验证：`bench.md` 有和上一次比的数字。

## 3. 村民

- [x] 3.1 D5 数据、存盘、登记、闲话。验证：「放一只」「存盘」和闲话的场景通过。
- [x] 3.2 场景测试（子代理）：`mods/vanilla_extra/tests/scenario/villager.rs`，`vanilla-extra-villager` 规格的每个场景一个。验证：文件里每个场景一个测试。
- [x] 3.3 D6 找工作、干活、补货。验证：「找工作」「补货」的场景通过。
- [x] 3.4 睡觉、碰头、闲逛、逃命、玩耍。验证：「一天怎么过」「逃命」的场景通过。
- [x] 3.5 食物、生小孩、种地。验证：「食物和生小孩」「种地」的场景通过。
- [x] 3.6 源码对照（只读子代理）：`Villager`、`AbstractVillager`、`gossip/`、全部村民行为和感应器。验证：写进 `review.md`。

## 4. 交易菜单

- [x] 4.1 D9 菜单规则。验证：「买东西」「升级」「价钱」的场景通过。
- [x] 4.2 D9 界面，`MenuPainter` 的滚动和拖动。验证：「交易界面」的场景通过；专用服务器两个客户端的测试通过。
- [x] 4.3 四样物品。验证：「交易要的物品」的场景通过。
- [x] 4.4 每种职业一个测试，比全部五级的交易单；还等别的线的写在注释里。验证：13 个测试通过。
- [x] 4.5 源码对照（只读子代理）：`MerchantMenu`、`MerchantContainer`、`MerchantResultSlot`、`MerchantScreen`。验证：写进 `review.md`。

## 5. 模型

- [x] 5.1 成体、小的、傻子的模型，衣服、职业、等级的层，手里的东西，摇头、睡姿。验证：「样子」的场景通过。

## 6. 收尾

- [x] 6.1 场景对照表写进 `review.md`；统一审查（功能、稳定性能各一个只读子代理）。验证：最后一轮没有要改实现的采纳意见。
- [x] 6.2 变异检查：占工作方块、一天补两次、取走结果扣东西各去掉一处。验证：守着它的测试失败，写进 `review.md`。
- [x] 6.3 D10 性能。验证：`bench.md` 有 20 只、100 只的数字。
- [ ] 6.4 用 merge 合最新的 main，全量测试（CI 两个 job、本机那一半）。验证：全过。
- [x] 6.5 端到端：先写下 26.3 会显示什么，再拍走路（6～8 帧）、每种职业、睡觉、交易界面，单人和专用服务器各一遍，逐张看。验证：`review.md` 有视角、帧数、逐条结果。
- [ ] 6.6 归档，`git merge --no-ff` 合回 main，推送，删分支，留言板报。验证：main 的 CI release 编译通过。
