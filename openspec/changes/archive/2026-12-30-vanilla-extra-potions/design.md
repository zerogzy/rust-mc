# 设计

照的是 26.3：`world/item/alchemy/{Potion,Potions,PotionContents}.java`、`world/item/{PotionItem,BottleItem,TippedArrowItem}.java`、`world/effect/{MobEffects,HealOrHarmMobEffect,InstantaneousMobEffect}.java`、`core/cauldron/CauldronInteractions.java`、`world/level/storage/loot/functions/{SetPotionFunction,SetRandomPotionFunction}.java`。

## D1 药水内容在引擎里，药水由模组登记

新文件 `crates/sim/src/alchemy.rs`：

- `Registrar::potion(path, name, effects) -> Potion`：id 是当前命名空间加 `path`，`name` 是翻译键的后半（`Potion.name()`，长效、强效的和普通的一样）。`install` 时冻结，同名登记两次、路径不合法时启动失败。
- `PotionContents { potion, custom_color, custom_effects, custom_name }`，`PotionContents::of(&Stack)` 读组件，`put(&mut Stack)` 写组件。读过的按组件补丁的编号（`Stack::comps`）记住，补丁不会变，画图标、画手里的东西时不重复解析。
- `get_color`、`all_effects`、`name_key(prefix)`、`tooltip(scale)` 逐条照原版的同名方法。

放引擎里而不放模组里：战利品函数、`/give`、以后的药箭和生物扔药水都要读它；没有模组登记药水时表是空的，这些地方的行为和以前一样（`mod-loot` 的「不支持的函数」照旧）。

## D2 组件统一写法

`components::check` 遇到 `minecraft:potion_contents`：收 `"water"`、`"minecraft:water"` 和整个对象三种写法，存成对象，id 补全命名空间；没登记过的药水、写坏的颜色和效果报错。表是空的时照旧原样收下。读存档不走 `check`，存档里认不出的药水留着原来的数据，当成没有药水，不丢。

## D3 瞬时效果

`MobEffect` 加 `is_instantaneous()` 和 `apply_instantaneous_effect(c, amplifier, scale)`，默认不是瞬时的。`EffectCtx` 加 `inverted_heal_and_harm()`（实体标签 `inverted_healing_and_harm`，数据已经在 `vanilla_entity_tags.txt`；玩家总是假）。

照原版分两条路（源码对照时改的，原来是加到身上的也当场作用，`/effect give … 5` 会少作用 4 次）：

- 加到身上（`Player::add_effect`、`Mobs::add_effect`）和别的效果一样存着，每刻作用一次：瞬时效果的 `should_apply_effect_tick_this_tick` 默认是剩余刻数大于 0，`apply_effect_tick` 默认照强度 1 作用。`/effect give` 的秒数对它是刻数。
- 直接作用（`PotionContents.applyToLivingEntity`）走新命令 `Cmd::InstantEffect { effect, amplifier, scale }`，`PotionContents::consumed(scale)` 把一份药水内容变成命令。

扣血的来源和归谁算（`indirectMagic`）在扔药水的变更里加。

## D4 效果挂在 `minecraft` 名下

`Registrar::mob_effect` 改成用当前命名空间（`in_namespace` 里是 `minecraft`），和方块、物品一样。`/effect` 找 `minecraft:` 的效果时，自带的找不到再找登记的。

## D5 喝

药水是普通的喝的东西（`Consumable`，32 刻，不看饿不饿）。`registered_food` 只认带冒号的名字，挂在 `minecraft:` 下的模组物品是短名，查不到；改成短名也查登记的数值，固定表照旧优先。喝完由 `finish_using_item` 照 `PotionContents.onConsume` 加效果，要拿到喝之前的那一叠，`ItemCtx` 加 `stack()`。换回玻璃瓶走现成的 `using_converts_to`。

## D6 名字和物品栏

`ItemBehaviour` 加两个方法：

- `name(&Stack) -> Option<String>`：翻译键（`Item.getName(ItemStack)`），没有起名、没有 `item_name` 时用它。
- `creative_stacks(item) -> Option<Vec<Stack>>`：创造模式物品栏里摆哪几样（`CreativeModeTabs.generatePotionEffectTypes`）。搜索页照旧按物品去重再展开。

## D7 水瓶

`sim::item::water_bottle()`：登记了药水 `minecraft:water` 就是装水的药水，没有时照旧是农夫琐事 2 的水瓶。认水瓶的地方改用 `is_water_bottle(&Stack)`，两种都认：农夫琐事 2、森罗酒馆、重制家具。这三个模组原来用的就是原版的水瓶，代用的那个是因为引擎没有药水。

`BottleItem.turnBottleIntoItem`：空瓶少一个，满瓶进物品栏，放不下掉在脚边；走 `Hand::trade`，规则一样。

## D8 测试放哪

内容、颜色、名字、提示文字、`check` 是 `sim` 的单元测试和场景测试；喝、装水、炼药锅、浇土走 `game::Game`（`mods/vanilla_extra/tests/scenario/potions.rs`）。46 种药水的效果、时长、等级逐条对照从 `Potions.java` 抄出的表。贴图着色、物品栏里的样子放到端到端。

## D9 兼容桥

桥的 `ItemStack` 本来就有组件编号（`comps`），但手上、给玩家、掉地上、换成别的这几个调用不带它，药水经过一次 Java 就空了。这几个调用末尾各加一个 `comps`。Java 不解析组件，药水由两个新的本地方法问引擎：`potion(item, comps)` 给药水的 id，`withPotion(item, comps, id)` 给换好以后的组件编号，引擎没有这种药水是 -1。

没装原版扩展模组时 `Items.POTION` 是桥自己建的替身，装水换成 `farmers_dislikes:water_bottle`；这个名字在农夫琐事2 做成模组时改过，桥里没跟着改，一建水瓶就抛异常，这里一起改对。两个模组都没装时没有水瓶，只记一次待办。

Java 的 `Items` 在收集模组登记的东西时就装载了，那时引擎里还没有 `minecraft:potion`。所以 `Items.POTION` 用 `Ids.late` 先建好，第一次用到编号时再和引擎的对上，前后是同一个对象。

## D10 平面图标每一层都换色

`Icons::render_look` 画平面图标时只换第 0 层的记号色，药水瓶身是第 1 层，露出了记号的绿色。改成和手里的走同一个函数。

## D11 填参数只留一份

客户端的 `Gui::fill` 自己写了一份填参数，不认 `%%`，药水提示显示成 `+20%% 速度`。改成调 `sim::text::fill`（照 `TranslatableContents.decomposeTemplate`）。
