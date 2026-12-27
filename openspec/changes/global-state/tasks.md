## 1. 世界和玩家的（D1）

- [x] 1.1 `HANDLED` 搬进 `Level`
- [x] 1.2 `LAST` 搬进 `Interact`
- [x] 1.3 背包外观搬进 `Level::pack_looks`，掉落物消失的判断改读它（画面也读它，和 3.1 一起改、一起提交）
- [x] 1.4 场景测试：「两个世界的传送带」「两个世界的背包」「两个人各挖各的」；`cargo test -p sim -p game`，提交

## 2. 接线器的外观（D2）

- [x] 2.1 `Level::cover_changes`，`Mesher` 留整张表，派任务时在列数据里换掉附近的几格
- [x] 2.2 客户端在收区块变化之前递过去，读档、换世界
- [x] 2.3 场景测试：「装上和拆掉」「读档」「换世界」；`cargo test -p world -p sim`，提交

## 3. 画物品（D3）

- [x] 3.1 画面读 `gui::pack_look`，单人抄 `Level::pack_looks`，联机抄 `replica.items.looks`
- [x] 3.2 场景测试：「样子跟着变」；`cargo test -p client`，提交

## 4. 守住（D4）

- [x] 4.1 扫源码的测试和名单，逐条核对第 6.1、6.3 节和兼容桥的
- [x] 4.2 变异检查做最要紧的 1 处：网格不看 `covers`；其余记 `debt.md`；提交

## 5. 收尾

- [x] 5.1 debug 客户端看视图：背包和物品的样子、穿墙接线器；自查写 `review.md`、`debt.md`，收尾说明放在 `demo\global-state收尾说明.md`
- [x] 5.2 归档，留言板报名下一趟
- [ ] 5.3 全量测试：成批合回，两半在那一趟的最上层跑。测过以后分支不再加提交，所以这里不打勾，结果写在合回 main 的合并说明里
