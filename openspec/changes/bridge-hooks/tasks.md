# Tasks

每组：先由子代理只看规格写场景测试（先看它因为没有实现而失败），再写实现和单元测试，单项测试通过、自查以后提交。照抄原版的部分在提交后派只读子代理对照源码。审查记录写进本目录的 `review.md`，跑分写进 `bench.md`。

场景测试用 `crates/jvmbridge/testmod/` 里现编的测试模组，不读本机的模组 jar。

## 1. 方块

- [x] 1.1 写接口：重写位照 D1 重排，空壳类补上缺的方法和参数类。验证：`cargo check -p jvmbridge` 通过，两边的位对得上的单元测试通过。
- [x] 1.2 派子代理写场景测试 `crates/jvmbridge/tests/scenario_compat_bridge_hooks.rs` 和测试模组 `rmc_test_hooks`：没重写的不进 JVM（方块部分）、能不能待在这里、能不能被顶掉、玩家拆之前、踩上去和摔上去、红石信号、摆着时的动静、遮光用自己的形状。验证：能编译，因为没有实现而失败。
- [x] 1.3 实现 `canSurvive`、`canBeReplaced`、`playerWillDestroy`、`stepOn`、`fallOn`。验证：对应的场景通过。
- [x] 1.4 实现 `getSignal`、`getDirectSignal`、`isSignalSource`、`useShapeForLightOcclusion`、`animateTick`。验证：1.2 的场景全部通过，`scenario_compat_bridge` 通过。
- [x] 1.5 引擎：`entity_inside.rs` 按方块登记、带位置；引擎类也调 `player_will_destroy` 和给信号的方法（D9），每件单独提交，动 `behavior.rs` 前在留言板说。桥接上 `entityInside`。验证：身子在方块里、栅栏的子类、楼梯给信号的场景通过；`scenario_entity_inside`、`kaleidoscope_grilling` 的测试不改、照样通过。
- [x] 1.6 自查，提交后派只读子代理对照源码。验证：`review.md` 里有意见和处理。

## 2. 物品

- [x] 2.1 派子代理写场景测试：按住使用的物品、按物品算的名字、没重写的不进 JVM（物品部分）。验证：能编译，因为没有实现而失败。
- [x] 2.2 实现 `startUsingItem`、`getUseDuration`、`onUseTick`、`releaseUsing`、`getName`。验证：2.1 和 `scenario_compat_bridge_items` 通过。
- [x] 2.3 自查，提交后派只读子代理对照源码。验证：`review.md` 里有意见和处理。

## 3. 生物

- [x] 3.1 派子代理写场景测试：生物的每刻和移动、生物出生、右键生物、生物的声音、没重写的不进 JVM（生物部分）。验证：能编译，因为没有实现而失败。
- [x] 3.2 先读稳定性能审查必查项，再实现。验证：3.1 和 jvmbridge 里生物的场景通过。
- [ ] 3.3 量每刻回调的代价：没重写、重写了空的，各 1000 只。验证：数字写进 `bench.md`，没重写的和 main 没有差别。
- [x] 3.4 自查，提交后派只读子代理对照源码。验证：`review.md` 里有意见和处理。

## 4. 事件

- [x] 4.1 派子代理写场景测试：受伤和死亡事件、收得到取消了的事件。验证：能编译，因为没有实现而失败。
- [x] 4.2 实现。验证：4.1 和 `scenario_compat_bridge_events` 通过。
- [x] 4.3 自查，提交后派只读子代理对照源码。验证：`review.md` 里有意见和处理。

## 5. 收尾

- [ ] 5.1 端到端测试，真 jar、真客户端，照五条截图规则：Macaw 的灯和灯笼有火苗；`TikiTorch`、`TorchObject` 悬空放不下；铁轨桥插红石火把给信号、拆掉还火把；拆车库门顶上那几格、阳台栏杆掉的东西和 jar 里写的一样；带刺的栅栏扎人；屋顶下面的光。单人默认选项和专用服务器各一遍。验证：每一条写明看了哪几张。
- [ ] 5.2 跑分 `bench_hooks`，没装模组、装桥的模组，都和 main 比；实体穿过方块（D9）单独列。验证：数字写进 `bench.md`。
- [x] 5.3 统一审查（功能、稳定性能），改动从提案提交算起。验证：没有采纳的要改实现的意见。
- [ ] 5.4 merge 最新的 main，跑全量测试，两半都过。验证：同一个提交上 CI 和本机都是绿的。
