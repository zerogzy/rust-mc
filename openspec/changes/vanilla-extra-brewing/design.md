# 设计

对照的源码：26.3 `BrewingStandBlockEntity`、`BrewingStandBlock`、`BrewingStandMenu`、`BrewingStandScreen`、`BrewingRecipe`、`PotionIngredient`、`BrewingFuel`、`NetherWartBlock`。

## D1 配方

`vanilla_extra` 以 `minecraft` 命名空间登记配方类型 `brewing` 和同名的序列化器，解析成 `Brewing { input, reagent, output }`：材料是物品加可选的 `potion_contents.potions`（一个药水或一串），产出带 `minecraft:potion_contents`。

官方 jar 现在只读「和物品同名」的那一条配方（`rules/jar.rs` 的 `official`）。加 `Registrar::official_recipes("brewing")`：把 `data/minecraft/recipe/brewing/` 下的 json 全读进来，走和模组 jar 一样的路。`modjar` 加 `list_official(前缀)`。读不到官方 jar 时照旧写一条警告，酿造台能开、什么也酿不了。

查配方每刻都要做（`isBrewable`），279 条不能每刻比三遍：规则表装好以后按材料物品分好组（一种材料最多 45 条），「是不是材料」「能不能放瓶子格」是两个集合（`RecipePropertySet.BREWING_REAGENTS`、`BREWING_INPUTS`）。没有材料、没有瓶子的酿造台一次哈希查找都不做。

同一对输入有几条配方时取第一条，次序是配方 id 的次序（原版是 `RecipeMap` 的次序，官方的 279 条没有重的）。

## D2 酿造台的方块实体

自己的数据 `BrewingStand { brew_time, total_brew_time, fuel, total_fuel, speed_multiplier, ingredient, bits }`；存档的键照原版 `BrewTime`、`total_brew_time`、`Fuel`、`total_fuel`、`speed_multiplier`，`ingredient` 和 `bits`（`lastPotionCount`）不存：读出来时材料取第 3 格现在的，瓶子的样子下一刻重算。

每刻照 `serverTick` 逐行搬，次序不变：先吃燃料，再看能不能酿，再走进度，最后改方块状态（`setBlock` 的标志是 2，不通知邻居）。保留的原版细节：

- 正在酿时换了材料的种类就归零，已经用掉的燃料不退；同一种材料换一组不归零。
- 正在酿时拿走瓶子、只要还有一个能酿的就不停；半路放进来的瓶子也一起酿成。
- 燃料用完、`fuel` 到 0 时正在酿的这一次照样酿完。
- 材料、燃料有合成剩余物的（龙息剩玻璃瓶）：格子空了就放进格子，没空就掉在旁边。

燃料是物品组件 `brewing_fuel`（26.3 只有烈焰粉有，20 次、速度 1）。引擎没有这个组件，先写成 `sim::item::brewing_fuel(&Stack) -> Option<(次数, 速度)>`，只认烈焰粉；模组 jar 里带这个组件的物品也没有，欠账里记一句。

## D3 格子数

`BlockEntityType` 的格子数要是 9 的倍数，因为默认打开的是箱子界面（现行规格 `block-entity` 的场景「格子数不是 9 的倍数」，不动它）。加 `BlockEntityType::with_menu(blocks, slots, title)`：说明它有自己的菜单，格子数 1 到 54 都行；对它调 `open_container` 写一条警告、不打开。不用 9 格凑数：比较器的读数按格子数平均，凑数会算错。

## D4 菜单

- 格子的 `may_place`、`can_place_item`、`quick_move`、`max` 现在拿到的是只有编号的物品（`Stack::new(id, 1)`），看不到药水内容。点击、拖动、Shift 点击、数字键全改成给真的那一个。瓶子格收 `isPotionInput`：标签里的四种和配方输入里的物品；材料格收配方的材料；燃料格收燃料。
- `MenuSlot::on_take(fn(&mut Level, &Stack))`（`Slot.onTake`）：玩家从这一格拿走东西以后调，左键、右键、数字键、Shift、Q、双击收集都算；漏斗不算。酿造台用它触发 `brewed_potion`。
- `MoveTo::then_stop()`：这一段搬动了就结束，不再搬剩下的。原版 `quickMoveStack` 对烈焰粉搬进燃料格以后返回 `EMPTY`，剩下的留在物品栏，不接着往材料格放。
- 数字键、拖动这几条路 `fix/container-clicks`（零碎小修）正在改，它先合；本变更在它上面改。

## D5 漏斗和比较器

类型标成 `not_container`，登记物品能力：上面只有第 3 格，下面 0 到 3，侧面 0、1、2、4（`getSlotsForFace`）。放：燃料格收燃料，材料格收材料，瓶子格收瓶子而且要空着。抽：第 3 格只能抽玻璃瓶，别的格随便抽（没酿好的也抽得走，原版就这样）。比较器按 `signal_from_container`。

投掷器、合成器往酿造台里放走的也是这套规则。合成器原来只认容器和堆肥桶，加上物品处理器（NeoForge 给 `CrafterBlock` 的补丁）。

## D6 界面

背景 `textures/gui/container/brewing_stand.png` 和标题由引擎画（起过名字的酿造台显示自己的名字），`MenuScreen::centered_title` 让标题居中；其余的在 `extract_labels` 里画。燃料条 (60, 44) 18×4，长度 `clamp(ceil(18 × fuel / total_fuel), 0, 18)`；进度 (97, 16) 9×28，从上往下；气泡 (63, 14) 12×29，长度按 `BUBBLELENGTHS[brew_time / 2 % 7]`，从下往上。瓶子格空着画 `container/slot/potion`、燃料格空着画 `container/slot/brewing_fuel`（新加的 `MenuSlot::no_item_icon`，`Slot.getNoItemIcon`）。

两个客户端开着同一个酿造台时看到的一样：数据是方块实体的，每刻变就发。没人开着界面时不发；有人开着时，附近没开界面的客户端也收得到进度和燃料的数（格子里有什么不发），引擎的方块实体同步不分人；瓶子的样子走方块状态，谁都看得见。

## D7 地狱疣

`NetherWartBlock`：`age` 0 到 3，形状高 5、8、11、14（1/16 格），随机刻 1/10 长一段，不看亮度；种在 `supports_nether_wart`（灵魂沙）上，骨粉不起作用。物品 `nether_wart` 改成放得下的（`createBlockItemWithCustomItemName`，名字仍是物品的），在“原材料”页的位置不变，另放一样到“自然方块”页。掉落照官方 jar 的战利品表。物品 id 不变，存档里的地狱疣照旧。

## D8 缺的材料

底层和别的线都没有烈焰棒、烈焰粉、旋风棒、恶魂之泪、幻翼膜、龙息、发酵蛛眼、海龟壳和灵魂沙：没有烈焰粉，酿造台没有燃料；没有灵魂沙，地狱疣没处种。都在 `items.rs`、`armor.rs`、`nether_wart.rs` 里登记。它们掉落的生物（烈焰人、恶魂、旋风人、幻翼、末影龙）还没有，从哪来写在 debt.md。

灵魂沙的碰撞箱矮 2/16，但照原版仍算撑得住东西、导红石信号、画阴影（`getBlockSupportShape` 是整格、`isRedstoneConductor` 恒真、`getShadeBrightness` 0.2），这三样引擎都从碰撞箱推。加 `BlockProps::full_support()`，照整格算。它也闷人、挡水（`isSuffocating` 恒真、`blocksMotion`），`full_support` 一起设。水里的气泡柱、灵魂火引擎没有，记欠账。

海龟壳是 `Player.turtleHelmetTick`：挂在 `PlayerTick` 上，每刻一次。
