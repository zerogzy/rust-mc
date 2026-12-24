# compat-bridge 欠下的事

冲刺结束后并进 `docs/待办.md`。

## 本变更范围之外、桥还不支持的

design.md 里写明不做的：带 Mixin 的 jar、Java 写的渲染器和界面、物品行为（`Item.use` 这一类）、模组事件、方块实体、菜单、实体、联机。

- 跨模组依赖、往别的命名空间注册、物品放下的是别的模组的方块：不支持；最后一种当成普通物品并写一条日志。
- `IEventBus` 上的监听、`gameEvent`、`addParticle`、`Entity.hurt`：Java 调得到，不做事，每种只警告一次。
- 方块、物品、流体以外的标签当成没有。
- `Level.scheduleTick` 的流体版本不做事。

## 和原版有差别的

- 引擎里没有的原版方块（`barrier`、`blackstone`、下界砖、石英块、绯红木和诡异木的木板、门、活板门）只是属性替身：模组能复制它们的属性，世界里没有这些方块。`potion` 物品同样是替身，拿它比较总得到否。
- 引擎自己的原版类的 `setPlacedBy` 总是先做原版那份，再调 Java。
- 引擎类收到的 `neighborChanged` 里，"哪个方块变了"给的是自己。
- `useShapeForLightOcclusion` 没有接。
- 模组自己的门、活板门的 `BlockSetType` 从名字推，认不出的当橡木（影响开关声音和手能不能开）。

## 其余六个 Macaw jar（任务 8.1、8.2）

不用补类就全装上了：每种方块都放得下，空手右键、旁边放一个、拆掉都没有 Java 错误（`jar_compat_bridge` 里各有一条测试）。只有窗户、活板门、小径逐项核对过行为，这六个没有。

| jar | 方块 / 物品 | 还缺什么 |
|---|---|---|
| 楼梯 1.0.2 | 240 / 240 | 切石机配方 |
| 屋顶 2.3.3 | 633 / 635 | 切石机配方 |
| 栅栏 1.2.1 | 198 / 198 | 切石机配方 |
| 灯 1.1.5 | 145 / 145 | 4 种台阶的战利品表用了条目的 `functions`，拆了不掉东西 |
| 门 1.1.5 | 300 / 313 | 战利品表的池用了 26.3 的单数 `condition`、条目用 `match_block`，门拆了不掉东西；开关门的 `gameEvent` 不做事 |
| 桥 3.1.2 | 157 / 158 | 切石机配方 |

切石机配方和战利品表的写法由变更 `mod-recipes-loot` 补（注意门的 jar 用的是 `condition`、`match_block`，不是 `conditions`、`block_state_property`）。

六个 jar 里重写了、引擎还不会调的方法（启动时各写一条日志）：桥的 `animateTick`、`getSignal`、`isSignalSource`、`playerWillDestroy`；门、楼梯的 `playerWillDestroy`；栅栏的 `entityInside`；灯的 `animateTick`、`canSurvive`；屋顶的 `useShapeForLightOcclusion`。照字节码看，后果是：灯没有粒子；火把类的灯（`TikiTorch`、`TorchObject`）能放在悬空的地方；插了红石火把的铁轨桥（`Rail_Bridge`）不给红石信号，拆掉不还火把；带刺的栅栏不扎人；生存模式拆车库门的顶段、阳台栏杆时，类里另外掉的物品不掉。

装着家具 jar 时 `minecraft:mineable/axe` 整个不加载，桥装的木制方块用斧头挖也会变慢；这是原有的问题，见 `docs/待办.md` 第 12 条。

方块贴图最多 8192 张（四张数组），超过仍会在启动时退出。

## 收尾没做的

- 照冲刺的临时例外，没派审查子代理，没做源码对照的逐条复查；自查记录在 `review.md`。
- 客户端跑分没有能用的数字：当晚显卡升不上频，main 自己也只有 10～20 fps（见 `bench.md`）。显卡正常时要和 main 重量一次，两边放同样的 jar。
- 装八个 Java 模组时，启动比不装多出来的时间里，只有 JVM 和模组代码的约 1～1.7 秒量清楚了，其余的没拆开；内存峰值也没量准。
