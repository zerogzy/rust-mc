# Design

## Context

- `ItemBehaviour` 只有 `finish_using_item(&self, &mut ItemCtx)`，在默认结算以后调，不能换物品。
- 右键流程在 `crates/client/src/interact.rs` 的 `start_use`：右键方块事件 → 右键实体事件和生物反应（`touch`）→ 使用物品事件 → 主手、副手各走一遍（方块的反应 → 按名字的物品表 → 放方块 → 按名字的对空使用 → 食物）。
- 旋转、镜像在 `world::turn`，按属性名猜（有 `facing` 就转 `facing`），看不到 sim 里的方块行为。
- 事件处理器的 `Ctx` 是只读的，放置状态的计算 `Edits::plan` 要 `&mut Level`。

对照的 26.3 代码（`reference/原版源码-26.3`）：`Minecraft.startUseItem`、`MultiPlayerGameMode.performUseItemOn`、`ServerPlayerGameMode.useItem`、`Player.interactOn`、`ItemStack.use/useOn/finishUsingItem/applyAfterUseComponentSideEffects/hurtAndBreak`、`Item`、`BlockItem.useOn`、`Consumable`、`UseRemainder`、`BlockBehaviour.rotate/mirror`、`Rotation`、`Mirror`、`HorizontalDirectionalBlock`、`CrossCollisionBlock`、`CookingFuel`、`AbstractFurnaceMenu.isFuel`。

jar 里读到的（`javap`）：

- 窗户 `Hammer`、`Key`（继承 `Hammer`）、`ToolTip` 只重写了 `appendHoverText`，各一行灰色的翻译文字：`mcwwindows.hammer.desc`、`mcwwindows.key.desc`、`mcwwindows.crafting.desc`。锤子换样式、钥匙上锁写在窗户方块里，已经移植。
- `FuelItemBlock.getBurnTime`、家具 `ItemBlock.getBurnTime`、`CraftingItem.getBurnTime` 返回 300，但原版和 NeoForge 26.3 里都没有这个方法可覆写，也没有调用者；两个 jar 里都没有写 `COOKING_FUEL`。
- `rotate`：`WindowBase`（含 `ArrowSill`、`Blinds`）、`GothicWindow`、`WindowBarred`（含 `Window`）、`Curtain`、`Parapet`、`Shutter`、`OneWayGlass`（含 `OneWayPane`）、柜台 `Counter`（含两个子类）都是 `setValue(FACING, rotation.rotate(getValue(FACING)))`。
- `mirror`：只有 `WindowBarred`（含 `Window`）写了，`NONE` 返回原状态，其余 `state.rotate(mirror.getRotation(facing))`。`CurtainRod` 继承 `HorizontalDirectionalBlock`，两个都有。`ConnectedWindow`、`MosaicBlock` 两个都没有。马赛克玻璃板是原版 `StainedGlassPaneBlock`，用 `CrossCollisionBlock` 的。

## Goals / Non-Goals

**Goals:** 上面 proposal 列的每一样；存档格式不变；没带行为的物品、方块走的路不变。

**Non-Goals（收尾时抄进 `debt.md`）：**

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

## Decisions

### D1 使用时的上下文 `ItemUse`

新文件 `crates/sim/src/item_use.rs`。`ItemUse` 带：玩家（只读）、哪只手、潜行、手上这一叠（可改）、命令。方法：

- `stack()`、`set_stack(Slot)`（直接改手上这一格，等于原版改 `ItemStack` 或 `setItemInHand`）、`consume(n)`（`ItemStack.consume`：创造模式不减）、`shrink(n)`（`ItemStack.shrink`：谁都减）、`transform_to(Slot)`（`heldItemTransformedTo`）。
- `hurt_and_break(n) -> bool`、`hurt_without_breaking(n)`。
- `start_consuming()`：默认的 `Item.use` 对食物做的事（`Consumable.startConsuming`）。
- `player()`、`creative()`、`sneaking()`、`offhand()`、`cmd(Cmd)`。

世界不放进 `ItemUse`，另给 `&mut BlockCtx`（和方块行为同一个类型：读写方块、放声音、随机数、打开容器）。`interact_living_entity` 再给 `&mut Mob`。

返回值用现有的 `InteractionResult`。它是 `Copy` 的，装不下换成的物品，所以 `heldItemTransformedTo` 记在 `ItemUse` 里，只在返回 `Success`、`Consume` 时生效。

没选：把世界和手合成一个上下文。方块行为已经有 `BlockCtx`，合起来要把它的方法再写一遍。

### D2 `use_on`、`use_item` 插在哪

派发函数在 sim（`Edits::mod_item_use_on`、`mod_item_use`、`mod_item_interact`），`interact.rs` 每处只加一次调用。先问 `item_behavior::of`，没有行为就走原来的路。

每只手：

1. 方块自己的反应（潜行且手里有东西时跳过，不变）。
2. `use_on`。`Success`、`Consume`：到此为止。`Fail`：整次右键结束，不轮到对空使用和另一只手（`startUseItem` 里 `Fail` 直接 `return`）。`Pass`：接着往下。
3. 原来的按名字的表、放方块。带行为的方块物品：原版 `BlockItem` 的子类一般写成"自己处理，否则 `super.useOn`"，这里 `use_on` 返回 `Pass` 就是调 `super`，接着放方块。不想放就返回 `Fail`。
4. `use_item`，在 `RightClickItem` 类的老处理（森罗烧烤穿串）之后、按名字的对空使用之前。默认实现是 `start_consuming()`。`Success`、`Consume` 到此为止；`Fail`、`Pass` 轮到另一只手（`startUseItem` 里只有 `Success` 才 `return`）。带行为的物品不再往下走按名字的对空使用。

`Success` 挥手，`Consume` 不挥手。

创造模式：`use_on` 之后，手上还是同一种物品时数量还原成用之前的，`transform_to` 不生效（`performUseItemOn` 的 `hasInfiniteMaterials` 分支）；`use_item` 的 `transform_to` 照样生效（`ServerPlayerGameMode.useItem` 不看模式）。

### D3 `interact_living_entity`

在 `touch` 里每只手：先是生物自己的反应（`Mobs::interact`），没反应再问行为（`Player.interactOn` 的顺序）。`Success`、`Consume` 结束；其余接着轮到另一只手，两只手都没反应就照没点到生物往下走。创造模式给行为的是手上物品的拷贝，改动丢掉（原版 `itemStack = itemStackClone`）。右键实体事件被取消时不调。

### D4 耐久

`hurt_and_break(n)`：物品没有耐久、或者创造模式时什么都不做，返回 false。否则损坏值加 n，到上限时这一叠少 1 个、损坏值清零（现有的耐久物品都是一叠 1 个，等于没了），在玩家位置放 `entity.item.break`（音量 0.8，音调 0.8 加 0 到 0.4 的随机数，照 `LivingEntity.breakItem`），返回 true。`hurt_without_breaking(n)` 最多损坏到上限减 1。加法用饱和加，不溢出。

### D5 吃完的完整语义

`ItemBehaviour::finish_using(&self, &mut FinishUse) -> Slot`，默认实现 `f.consume(); f.stack()`。`FinishUse::consume` 就是 `Consumable.onConsume`：加饥饿值、饱和和食物效果，非创造模式减 1 个。行为可以在它前后做事、不调它、返回别的物品。

返回以后照 `ItemStack.finishUsingItem` 对返回的物品做 `USE_REMAINDER`（非创造，返回的数量比吃之前少才换）：返回的是空的就变成换成的物品，否则换成的物品进背包、放不下掉在脚下。然后写回手上，最后照旧调 `finish_using_item`。所以没重写 `finish_using` 的物品，结果和现在一样，`item-behavior` 的规格不变。

加饥饿值在 client 是 `eat_effects`（带老模块的效果），在 sim 的测试入口是 `Player::consume`，所以 `FinishUse` 里装一个闭包，由调用方给。

### D6 燃料和提示文字

- `ItemProps::cooking_fuel(ticks: u16)`；`Item` 加 `fuel: u16`。`Rules` 建好以后把 `fuel > 0` 的模组物品并进燃料表，熔炉、JEI、发电机都查这一张表，不用各改。
- `append_hover_text(&self, &Stack, &mut HoverText)`。`HoverText` 有 `translatable(键, 颜色)`、`translatable_args(键, 参数, 颜色)`、`literal(文字, 颜色)`、`shift()`（按着 Shift，`hasShiftDown`）。颜色是 ARGB，常量 `GRAY = 0xFFAA_AAAA`。client 在 `stack_lines` 里名字之后、耐久之前插进去（原版顺序：名字、`appendHoverText`、组件、最后是耐久）。

### D7 处理器里查放置状态

`Ctx::placement(item, hit, actor, sneaking) -> Option<(IVec3, BlockId)>`：这个物品点在 `hit` 会放到哪一格、放成什么状态；放不了（不是方块物品、位置不能替换、站不住、撞着玩家、行为返回 None）是 None。`Ctx::survives(state, pos) -> bool` 是 `canSurvive`。

实现：在只读的 `View` 上套一个临时的 `Edits`，配一个空的 `Level`，调现成的 `Edits::plan`、`survives`，不写回。`plan` 这条路只读方块，不读 `Level` 里的东西。空 `Level` 只在查的时候建。

没选：给 `Ctx` 一份真的 `&mut Level`。处理器运行时 `Level` 正被事件总线借着，而且会让处理器能改世界。

`UseItemOn` 加 `point`、`inside` 两个字段和 `hit()` 方法，不然处理器分不出点的是上半格还是下半格。造这个结构体的地方一起改（client 一处、`modtest` 两处、家具场景测试一处，只补字段，不动断言）。

### D8 旋转和镜像

`sim::behavior` 加 `Rotation { None, Clockwise90, Clockwise180, Counterclockwise90 }`（带 `rotate(方向名)`）、`Mirror { None, LeftRight, FrontBack }`（带 `rotation_of(方向名)`、`mirror(方向名)`），`BlockBehaviour` 加 `rotate`、`mirror`，默认返回原状态。

`sim::behavior::rotate_state(id, quarter)`、`mirror_state(id, axis)` 和 `world::turn` 的同名函数参数一样：模组方块问行为，其余交给 `world::turn`。上下翻（axis = Y）不是原版的 `Mirror`，照旧走 `world::turn`。调用方（轻松建造两处、沉浸工程锤子和转台、多方块）换成这两个。

## Risks / Trade-offs

- [`start_use` 是所有右键的必经之路，插错了会弄坏老物品] → 每处都先判 `item_behavior::of` 是 `Some`；client 和 sim 的现有测试全跑；展示清单 16 个视图收尾再走一遍。
- [`sim::uses::item_inner` 对名字以 `_axe`、`_hoe`、`_shovel` 结尾的物品会套工具逻辑，模组物品也会撞上] → 行为先问；返回 `Pass` 的照旧往下走，记 `debt.md`。
- [窗户、柜台镜像后的朝向和现在不一样] → 照 jar，用户定过移植模组照 jar 的实际行为。
- [和 `mod-menus`、`compat-bridge` 同时改 `interact.rs`、`hooks/mod.rs`] → 新代码放新文件，每组开始前合 main。
