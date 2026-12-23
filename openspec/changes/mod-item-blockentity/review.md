# 审查记录

冲刺期间不派审查子代理（`docs/冲刺.md` 例外 2），收尾时主代理自查一次，场景对照表和自查结果由主会话在 6.1、6.2 写在本文件开头。下面是各组实施时记下的结论。

## 6.1 场景对照表

测试文件简写：

- 「sim 物品」= `crates/sim/tests/scenario_item_behavior.rs`
- 「client 物品」= `crates/client/src/scenario_item_behavior.rs`
- 「sim 实体」= `crates/sim/tests/scenario_block_entity.rs`
- 「client 实体」= `crates/client/src/scenario_block_entity.rs`
- 「spooky」= `mods/ls_spooky_foods/tests/scenario_ls_spooky_foods.rs`
- 「client spooky」= `crates/client/src/scenario_ls_spooky_foods.rs`

### item-behavior（16 个场景）

| 场景 | 测试 |
|---|---|
| 吃完加饥饿值和饱和 | client 物品 `snack_adds_food_and_saturation` |
| 饱和不超过饥饿值 | sim 物品 `feast_saturation_capped_by_food_level` |
| 不饿吃不了 | client 物品 `full_player_cannot_eat_snack` |
| 标了不饿也能吃 | client 物品 `always_edible_drink_when_full` |
| 不写秒数时和面包同一刻吃完 | client 物品 `snack_finishes_same_tick_as_bread` |
| 写了 1.5 秒的比面包早 2 刻吃完 | client 物品 `soup_finishes_two_ticks_before_bread` |
| 没有食物数值的吃不了 | client 物品 `pebble_without_food_cannot_be_eaten` |
| 只有一个时手里变成换成的物品 | client 物品 `single_soup_becomes_bowl_in_hand` |
| 多个时换成的物品进背包 | client 物品 `stew_remainder_goes_into_inventory` |
| 背包满了掉在脚下 | client 物品 `stew_remainder_drops_when_inventory_full` |
| 创造模式不减也不换 | client 物品 `creative_keeps_drink_and_gets_no_bottle` |
| 吃完调用一次 | sim 物品 `tonic_behaviour_called_once` |
| 没吃完不调用 | client 物品 `tonic_not_called_when_released_early` |
| 调用时食物数值已经加上 | sim 物品 `tonic_sees_food_already_added` |
| 随机数是确定的 | sim 物品 `gamble_random_is_deterministic` |
| 面包的数值不变 | sim 物品 `bread_values_unchanged` |

### block-entity（22 个场景）

| 场景 | 测试 |
|---|---|
| 注册成功 | sim 实体 `注册成功` |
| 格子数不是 9 的倍数 | sim 实体 `格子数不是9的倍数` |
| 一个方块属于两种类型 | sim 实体 `一个方块属于两种类型` |
| 列表里有没注册的方块 | sim 实体 `列表里有没注册的方块` |
| 放下就有 | sim 实体 `放下就有` |
| 换成别的方块就没了 | sim 实体 `换成别的方块就没了` |
| 改属性时留着 | sim 实体 `改属性时留着` |
| 不属于任何类型的方块没有 | sim 实体 `不属于任何类型的方块没有` |
| 存下再读回来一样 | client 实体 `存下再读回来一样` |
| 存档版本号不变 | client 实体 `存档版本号不变` |
| 旧存档读得出来 | client 实体 `旧存档读得出来` |
| 生存模式挖掉 | sim 实体 `生存模式挖掉` |
| 创造模式挖掉 | sim 实体 `创造模式挖掉` |
| 被命令换掉 | sim 实体 `被命令换掉` |
| 空的不多掉东西 | sim 实体 `空的不多掉东西` |
| 右键打开三排 | client 实体 `右键打开三排` |
| 排数跟着格子数 | client 实体 `排数跟着格子数` |
| 放进去的东西在方块实体里 | client 实体 `放进去的东西在方块实体里` |
| 行为没要求就不打开 | sim 实体 `行为没要求就不打开` |
| 一个人开关各一次 | sim 实体 `一个人开关各一次` |
| 回调里放的声音 | sim 实体 `回调里放的声音` |
| 两个人开着时只调一次 | sim 实体 `两个人开着时只调一次` |

### ls-spooky-foods（19 个场景）

| 场景 | 测试 |
|---|---|
| 模组列表里有它 | client spooky `模组列表里有它` |
| 14 个物品都查得到 | spooky `fourteen_items_registered` |
| 最多叠多少 | spooky `max_stack_sizes` |
| 创造模式物品页 | client spooky `创造模式物品页` |
| 模型、贴图和名字从 jar 读 | client spooky `模型贴图和名字从jar读`（另有 `mods/ls_spooky_foods/tests/jar_coverage.rs` 查 jar 里每个物品的模型、贴图、名字和 15 个配方都读得到） |
| 营养和饱和系数 | spooky `nutrition_and_saturation_modifier` |
| 吃岩浆曲奇 | spooky `eat_magma_cookie` |
| 吃幽匿牛排时饱和封顶 | spooky `eat_sculk_steak_saturation_capped` |
| 幻翼恶魂饮料不饿也能喝 | client spooky `幻翼恶魂饮料不饿也能喝` |
| 其余的不饿吃不了 | client spooky `其余的不饿吃不了` |
| 蜘蛛眼汤吃 30 刻 | client spooky `蜘蛛眼汤吃30刻` |
| 饮料喝完剩玻璃瓶 | client spooky `饮料喝完剩玻璃瓶` |
| 骨头汤吃完剩碗 | client spooky `骨头汤吃完剩碗` |
| 变质鸡肉碗吃完不剩碗 | client spooky `变质鸡肉碗吃完不剩碗` |
| 灰烬苹果给抗火 | spooky `ashen_apple_gives_fire_resistance` |
| 灰烬苹果三成概率中毒 | spooky `ashen_apple_poison_thirty_percent` |
| 苦力怕蛋糕给抗性提升 | spooky `creeper_cake_gives_resistance` |
| 幽匿牛排给生命恢复 | spooky `sculk_steak_gives_regeneration` |
| 14 个物品的必得效果和对照表一致 | spooky `guaranteed_effects_match_table` |

### mcwfurnitures（25 个场景）

「家具」= `mods/mcwfurnitures/tests/scenario_mcwfurnitures.rs`，「client 家具」= `crates/client/src/scenario_mcwfurnitures.rs`。另有 `mods/mcwfurnitures/tests/jar_coverage.rs` 查 96 个方块的资源都从 jar 读得到。

| 场景 | 测试 |
|---|---|
| 模组列表里有它 | client 家具 `模组列表里有它` |
| 96 个方块和方块物品都查得到 | 家具 `九十六个方块和方块物品都查得到` |
| 硬度和爆炸抗性 | 家具 `硬度和爆炸抗性` |
| 资源从 jar 读 | 家具 `资源从jar读` |
| 创造模式物品页 | client 家具 `创造模式物品页` |
| 放置时朝向跟着玩家 | 家具 `放置时朝向跟着玩家` |
| 四个朝向的形状 | 家具 `四个朝向的形状` |
| 四种后缀形状一样 | 家具 `四种后缀形状一样` |
| 面朝北点在东半边 | 家具 `面朝北点在东半边` |
| 面朝北点在西半边 | 家具 `面朝北点在西半边` |
| 另外三个朝向 | 家具 `另外三个朝向` |
| 正好在中线上 | 家具 `正好在中线上` |
| 抽屉柜台没有合页属性 | 家具 `抽屉柜台没有合页属性` |
| 空手右键打开 | client 家具 `空手右键打开` |
| 拿着别的物品右键也是打开 | 家具 `拿着别的物品右键也是打开` |
| 拿着同一种柜台右键是放置 | 家具 `拿着同一种柜台右键是放置` |
| 拿着另一种柜台右键是打开 | 家具 `拿着另一种柜台右键是打开` |
| 普通柜台不能存东西 | 家具 `普通柜台不能存东西` |
| 里面的东西随存档 | client 家具 `里面的东西随存档` |
| 抽屉柜台的开关声 | 家具 `抽屉柜台的开关声` |
| 橱柜柜台的开关声 | 家具 `橱柜柜台的开关声` |
| 开关不改方块状态 | 家具 `开关不改方块状态` |
| 生存模式挖掉有东西的柜台 | 家具 `生存模式挖掉有东西的柜台` |
| 再放下是空的 | 家具 `再放下是空的` |
| 普通柜台只掉自己 | 家具 `普通柜台只掉自己` |

四份规格 16 + 22 + 19 + 25 = 82 个场景，各有一个测试；没有砍掉的组。

## 6.2 自查（主会话，2026-12-24，只做一次）

通读 `git diff origin/main...HEAD`（含帮手分支合进来的第 4、5 组），对着上面的表看了每个场景的测试，没有被削弱的（没有 `#[ignore]`、没有放宽的容差、断言照规格写）。

查了什么、查出什么：

1. **吃完结算的路径**（`crates/client/src/interact.rs` `eat`、`crates/sim/src/item_behavior.rs`）：行为拿的是吃之前复制下来的物品编号，手里减到 0 个、换成碗以后再调行为不会读到空手；创造模式不减不换但照样调行为（照 26.3 `finishUsingItem`）；原版食物查不到行为时返回空命令列表。没有会崩的地方。秒数换刻数 `(1.6 × 20) as u32` 在 f32 下正好是 32，有 `snack_finishes_same_tick_as_bread` 守着。结论：不改。
2. **打开容器的路径**（`sim::uses` `Edits::view`、`gui/screen.rs` `mod_title`）：空手 `holding_self(None)` 是 false，照常打开；界面开着时方块被挖掉，关界面时这一格已不是模组方块，`view` 落到原版那一段，原版那一段对空气什么都不做，不会崩；方块实体已经跟着方块移除，关上的回调不再调（原版 `stillValid` 失败后关界面时会对已移除的方块实体调 `stopOpen`，可能放一次关的声音）。结论：不崩、不丢东西（东西已在挖掉时掉出来），声音的差别看不出来，记 debt。
3. **方块实体的存和读**：存档格式没变，版本仍是 3（`存档版本号不变`）；旧存档读得出来（`旧存档读得出来`，固定数据 `crates/client/tests/data/save-v3-chest/`）；读档时模组方块按类型表定格子数，类型表里没有这个方块（比如模组被卸掉）时格子数是 0，里面的东西读档时被截掉。这和原版卸掉模组后方块变空气、方块实体丢掉的结果一样。结论：不改，记 debt。
4. **挖掉时里面的东西**：生存、创造、命令换掉三条路都掉（`生存模式挖掉`、`创造模式挖掉`、`被命令换掉`、`生存模式挖掉有东西的柜台`）。结论：不改。
5. **两个试点模组的数值抽查**：Spooky Foods 的叠数、营养、饱和系数、吃的时长、换成的物品、必得效果在 3.1 逐项对过 jar 字节码（见 `debt.md` 3.1 一节）；家具这次抽查了 `Counter` 的四个形状（`Block.box` 的 0/1/15/16 和代码一致）和 `CupboardCounter.getHinge`（四个分支的方向、`< 0.5` / `> 0.5` 的比较和 `hinge_of` 一致，正好 0.5 时是 left）。结论：对得上。
6. **帮手提出的 `minecraft:mineable/axe` 整个不加载**：装上家具模组后斧头挖木头不算对的工具。这是照 26.3 `TagLoader` 的结果，起因是只移植了家具模组的一部分；要修就得让框架对"模组没移植完的条目"和原版行为不一致，按 CLAUDE.md 属于"和原版有意不一致的偏差"，要用户定。结论：不改，记 debt，收尾说明里告诉用户。

本次自查没有要改代码的条目，没有修复提交。

## 4.1 存档确认（帮手会话，2026-12-24）

读 `crates/client/src/save.rs` 里方块实体的存和读：

- 存：`LevelData::capture` 把 `lv.entities` 里有内容的每一格写成一条 `Inside`（位置、`items`、`data`、`total`、`sign`、`title`、`home`、`queue`、`tech`、`attachments`），不看这一格是什么方块。
- 读：`LevelData::restore` 按位置找到这一格的方块，`Inside::back` 还原成 `BlockEntity`，再 `Level::restore`。`back` 里 `items.resize(sim::level::slots(sim::level::kind(id)), None)` 按方块的类截格子数：模组方块的类是 `Kind::Mod`，`slots` 给 0，格子会被截没。

结论：记录的格式和方块是哪一类无关，模组方块实体不用改格式就存得进去，存档版本号仍是 3，不用停下问用户。要改的只有 `back` 里截格子数这一行（按方块查格子数，模组方块查方块实体类型表），是读档的代码，不改格式。

旧存档的固定数据：`crates/client/tests/data/save-v3-chest/`（`world.json` 2.8 KB、`regions/r.0.0.bin` 55 字节），(0, 64, 0) 一个原版箱子，格子 0 是 5 个圆石。在还没改任何存档相关代码时，用分支上当时的代码（`e05b5ed`）经 `save::testkit::write` 写出，生成用的临时测试没有提交。`save.rs` 从 `de98bc8` 到 `e05b5ed` 没有改动（`git diff --stat de98bc8 e05b5ed -- crates/client/src/save.rs` 为空），所以它和 main `de98bc8` 写出来的一样。里面的世界名是 `rmc-test`，没有用户名和本机路径。
