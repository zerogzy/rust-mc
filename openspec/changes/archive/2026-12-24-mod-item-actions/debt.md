# mod-item-actions 欠下的事

冲刺结束后并进 `docs/待办.md`。

## 要用户知道的

- `docs/冲刺.md` 把窗户 `FuelItemBlock` 和家具物品的燃烧时间列为试点，前提不成立：`getBurnTime` 在原版和 NeoForge 26.3 里都没有了，燃料只看数据组件 `COOKING_FUEL`，两个模组的 26.3 jar 都没写它。所以照 jar，窗户和家具物品都**不能**当燃料（现行 `mcwwindows` 规格也这么写）。燃烧时间的接口（`ItemProps::cooking_fuel`）做了，用测试物品验证。

## 没做的（design.md Non-Goals）

1. 按住使用的非食物物品：`getUseDuration`、`onUseTick`、`releaseUsing`、`getUseAnimation`（弓、望远镜这类）。
2. 使用冷却（`USE_COOLDOWN`、`ItemCooldowns`）。
3. `use_on`、`use_item` 之后的 `USE_REMAINDER`（只有吃完时换）。
4. `Item.useOn` 之前的 NeoForge `onItemUseFirst`、`doesSneakBypassUse`。
5. `inventoryTick`、`onCraftedBy`、`hurtEnemy`、`mineBlock`、`isCorrectToolForDrops` 等其余 `Item` 方法；模组工具挖方块、打生物时自动掉耐久。
6. `CookingFuel.speedMultiplier`；烧完留下的物品（`craftingRemainder`）仍走 `rules.json`。
7. 附魔对耐久的影响（`processDurabilityChange`），坏掉时的碎屑粒子，进度统计。
8. `interact_living_entity` 只对 `Mobs` 里的生物；盔甲架、展示框、拴绳结不算。伤害目标要走 `Mobs::hurt`，行为里拿不到。
9. 提示文字的高级模式（F3+H）、`TooltipDisplay`、多段不同颜色拼成的一行。
10. 老模块按名字写的物品（`sim::uses`、`interact.rs` 里的）不迁成 `ItemBehaviour`。
11. 原版结构、结构方块对 `rotate`、`mirror` 的调用（世界生成里没有模组方块）。
12. 查放置状态时看不到 `Level` 里的方块实体等状态（D7）。
13. 模组自定义的 `BlockItem` 子类重写 `useOn` 不调 `super` 又返回 `PASS`：这里会接着放方块（D2）。

## 实施时记下的

- 性能验收欠着：只和记录、旧基线比过（`bench.md`），冲刺后要在机器安静时和同一时期的 main 交替跑。空规则下自然生成比记录慢 13%、挖方块慢 12%，没查原因。
- 没派审查子代理，冲刺后补一轮统一审查和源码对照。

- 模组食物吃完时的顺序：先 `finish_using`（带默认结算）和换容器，再调 `finish_using_item`。后者是 mod-item-blockentity 留下的旧方法，拿不到换过的物品；以后都改用 `finish_using`，可以删掉它。
