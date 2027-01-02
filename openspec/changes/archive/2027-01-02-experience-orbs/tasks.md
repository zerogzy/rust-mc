# 任务

每组是一个功能，组内先写场景测试，再写实现和单元测试，单项测试通过后一起提交，再做下一组。审查记录写进本目录的 `review.md`，数字写进 `bench.md`，没照搬的写进 `debt.md`。没有标"需用户"的任务。单项测试推 `change/experience-orbs-ci` 由 CI 跑；要读官方 jar 的测试名字以 `jar_` 开头。

## 1. 经验球本身

- [x] 1.1 先读 `docs/review-and-testing.md`「审查循环」的稳定性能审查必查项（存档、每刻的热路径）。写 D1、D2 的接口（`Orb`、`award`、`step`），函数体 `todo!()`。验证：`cargo check -p sim` 通过。
- [ ] 1.2 子代理写场景测试：`crates/sim/tests/scenario/experience_orbs.rs`「给经验」「经验球怎么动」（存和读放 `crates/server/tests/scenario/experience_orbs.rs`）。验证：能编译，因为没实现而失败。
- [x] 1.3 实现 `orb.rs`、每刻、存档。单元测试：11 种大小的拆法，存档里数值越界、缺字段。验证：1.2 通过；没有 `orbs` 的旧存档能读。
- [x] 1.4 `bench_hooks` 加 `orbs`。验证：`bench.md` 里有 2000 个球的每刻中位数，不超过 2 毫秒。
- [x] 1.5 提交前自查，提交。验证：本组场景都有测试，必查项逐条过完。
- [x] 1.6 源码对照（子代理，只读）：对 `ExperienceOrb`。验证：`review.md` 里有意见和处理。

## 2. 捡和经验修补

- [ ] 2.1 子代理写场景测试：`crates/game/tests/scenario/experience_orbs.rs`「捡经验球」「经验修补」，事件「取消捡」「改数量」。验证：同 1.2。
- [x] 2.2 实现 D4，`PickupXp`、`XpChange`、`LevelChange`。验证：2.1 通过，`player-experience` 原有的场景照旧通过。
- [x] 2.3 提交前自查，提交，源码对照（`Player.aiStep`、`repairPlayerItems`、`getRandomItemWith`、`PlayerXpEvent`）。验证：同 1.5、1.6。

## 3. 挖方块

- [x] 3.1 先 grep 出断言了 `BlockDrops` 形状的测试和模组，和本组一起改。验证：清单写在提交说明里。
- [ ] 3.2 子代理写场景测试：「挖方块给经验」，事件「改掉落」的石头部分。验证：同 1.2。
- [x] 3.3 实现 D5。验证：3.2 通过，`cargo test -p sim`、`-p vanilla_extra` 照旧通过。
- [x] 3.4 提交前自查，提交，源码对照（`Block`、`DropExperienceBlock`、`RedStoneOreBlock`、`SpawnerBlock`、`BlockBehaviour.onExplosionHit`）。验证：同 1.5、1.6。
- [x] 3.5 量挖石头、爆炸，改前改后。验证：`bench.md` 里有数字，差别在波动以内。

## 4. 生物、繁殖、玩家死亡

- [ ] 4.1 子代理写场景测试：「打死生物给经验」「繁殖给经验」，`player-experience`「玩家死亡掉经验」，`player-bow`「射死了掉东西」，事件「改掉落」的牛。验证：同 1.2。
- [x] 4.2 实现 D6、玩家死亡、`LivingExperienceDrop`；`vanilla_extra` 和各模组登记的生物核对点数。验证：4.1 通过；`review.md` 里有一张每种生物的点数对照表。
- [x] 4.3 提交前自查，提交，源码对照（`LivingEntity.dropExperience`、`Mob`、`Animal`、各 `xpReward`）。验证：同 1.5、1.6。
- [x] 4.4 量打生物，改前改后。验证：同 3.5。

## 5. 熔炉

- [x] 5.1 导出 `vanilla_cooking.txt`。验证：两次导出一样；条数和官方 jar 里四种烧炼配方一样多；故意给错的 jar 路径时非 0 退出。
- [ ] 5.2 子代理写场景测试：「熔炉给经验」。验证：同 1.2。
- [x] 5.3 实现 D7。验证：5.2 通过；没有 `RecipesUsed` 的旧存档能读。
- [x] 5.4 提交前自查，提交，源码对照（`AbstractFurnaceBlockEntity`、`FurnaceResultSlot`）。验证：同 1.5、1.6。

## 6. 联机和画面

- [x] 6.1 子代理写场景测试：「联机的经验球」（`crates/client/tests/scenario/`，专用服务器那条用真的服务端进程）、「经验球的样子和声音」的数值部分。验证：同 1.2。
- [x] 6.2 实现 D3，协议升至 53.10。验证：`c49788211` 的 CI 53245462124 两项通过，前两个联机场景和新物件的协议往返测试通过，本机 209 项通过。
- [x] 6.3 实现 D8。验证：6.1 全过，本能力的全部场景测试通过。
- [x] 6.4 提交前自查，提交，源码对照（`ExperienceOrbRenderer`、`ClientPacketListener.handleTakeItemEntity`）。验证：同 1.5、1.6。

## 7. 收尾

- [x] 7.1 端到端：先写下 26.3 该显示什么，再加测试视图 `orbs`。看静止的一排（近景、正常视距、白天、夜里）、挖矿掉球、飞向玩家、捡走的动画、经验修补，会动的连拍 6 到 8 帧；单人默认选项和专用服务器两个客户端各一遍。验证：`review.md` 里有清单和逐条结果。
- [x] 7.2 统一审查：功能、稳定性能两个只读子代理。验证：没有采纳的意见，或者采纳的都不改实现。
- [x] 7.3 改 `player-experience` 的 Purpose（去掉「经验球和靠玩得到经验的办法还没有」）。验证：`openspec validate --specs --strict` 通过。
- [x] 7.4 合最新的 main，全量测试（CI 两个 job、本机那一半）。验证：同一个提交上全部通过。
- [x] 7.5 交给合车会话：写 `merge-experience-orbs.md`。归档，合回 main。验证：main 上有合并提交。

## 归档时未勾选的原因

- 1.2 交接时经验球运动与存读场景已经和实现一起交付，没有未实现版本的失败记录。
- 2.1 捡取和修补的历史用例已随实现移植，后加的回归不能证明原用例先失败。
- 3.2 挖矿和石头掉落事件缺少实现前单独运行的记录。
- 4.1 生物、繁殖、死亡、弓箭和牛的事件用例已随实现接手，没有该组首次失败的证据。
- 5.2 熔炉存读有后续回归记录，不能据此确认最初烧炼场景曾在空实现上失败。
- 6.2 和 7.5 在交接时留给合车会话，协议分配和主线合并均由合车会话完成。
