# 设计

## Context

原版物品的三个组件已经在 `crates/sim/data/vanilla_components.txt` 里，`components::get` 能读到，`/give` 的补丁能盖。缺的是模组物品的默认值，和两处按名字写死的规则。

| 规则 | 现在 | 26.3 |
|---|---|---|
| 附魔值（战利品表、生物出生装备） | 看组件，模组物品没有默认值 | `EnchantmentHelper` 504、553 行 |
| 铁砧用材料修 | `sim::anvil::material` 按名字开头查表 | `ItemStack.isValidRepairItem` |
| 掉落物在火、岩浆里 | `game::tick` 按名字开头是 `netherite` 放过 | `ItemEntity.fireImmune`、`hurtServer` |
| 穿着的装备挨打 | 只认 `types` 正好是 `"#minecraft:is_fire"`，伤害只认 `Cause::is_fire()`（漏了 `HotFloor`） | `LivingEntity.doHurtEquipment`、`ItemStack.canBeHurtBy` |

## Goals / Non-Goals

注册能写这三样；引擎已经有的行为都看组件，不看名字。不加新行为：不做附魔台、铁砧花费、掉落物的生命值。

## Decisions

### D1 注册接口

`world::blocks::ItemProps` 加三个方法，名字照 `Item.Properties`：

- `fire_resistant()`：对应 `fireResistant()`，固定是标签 `minecraft:is_fire`。原版没有通用的写法，不多加。
- `enchantable(n: i32)`：不是正数时 `Builder::item` 返回错误，写明物品 id 和数值（`Enchantable` 的构造函数也拒绝）。
- `repairable(what: &str)`：`"#命名空间:路径"` 是标签，别的是完整物品 id，对应原版的两个重载。写法不对时 panic，和 `craft_remainder` 一样。

`ItemProps` 和 `Item` 上存 `fire_resistant: bool`、`enchantable: Option<i32>`、`repairable: Option<RepairItems>`，`enum RepairItems { Item(Identifier), Tag(Identifier) }`。

单个物品在 `Builder::finish` 里解析，这时所有模组都注册完了，后面的模组的物品也能写；别名换成真正的 id；找不到就启动失败，写明两个 id。标签不检查：原版的标签也可以是空的，不存在就当没有成员。

这三样和 `ArmorProps` 分开：`ArmorProps` 只管穿在哪和减伤，工具也要附魔值和修理材料。

### D2 默认组件

`components::default_of` 在 `own.is_none()`（导出的原版表里没有这种物品）时按 `Item` 的字段拼出组件，写法和导出的表一样：

- `{types:"#minecraft:is_fire"}`
- `{value:15}`
- `{items:"rmc_test_a:alloy_ingot"}` 或 `{items:"#minecraft:planks"}`

在 `minecraft:` 命名空间登记的原版物品以导出的表为准，和 `equippable`、`attribute_modifiers` 现在的先例一样。`Item` 上的字段只有 `default_of` 读，规则一律走 `components::get`，这样补丁才盖得住。默认值不进存档，也不发给客户端。

### D3 伤害类型怎么比

`components::can_be_hurt_by(s, cause)` 对应 `ItemStack.canBeHurtBy`：没有 `damage_resistant` 就是能伤；有就看 `types` 里有没有这种伤害。比较用现成的 `blocking::listed`（标签、单个 id、一列都认），改成 `pub(crate)`，不另写一份。组件写坏了（没有 `types`、类型不对）当作没有，存法照旧。

`enchantment_helper::wears_when_hurt` 改用它，不再先问 `cause.is_fire()`。`hot_floor` 在原版的 `is_fire` 标签里，所以岩浆块也算。

### D4 掉落物

`game::tick` 的判断改成：

- 在火、灵魂火里：`can_be_hurt_by(InFire)` 就烧掉。
- 在岩浆、岩浆锅里：`can_be_hurt_by(InFire)` 和 `can_be_hurt_by(Lava)` 都成立才烧掉。原版 `Entity.lavaHurt` 先问 `fireImmune()`，掉落物的 `fireImmune()` 是 `!canBeHurtBy(inFire)`，再走 `hurtServer(lava)`。

先看那一格是不是火或岩浆，是才查组件，平时不多花时间。碰到就当场消失，照旧。

### D5 铁砧

`anvil::is_valid_repair_item(s, with)` 对应 `ItemStack.isValidRepairItem`：读 `s` 的 `repairable` 组件的 `items`，可以是标签、单个 id 或一列 id，别的写法当作没有。

`repair` 的次序照 `AnvilMenu.createResult`：

1. `s` 有耐久，而且第二格是它的修理材料：每个修 `min(损坏, 最大耐久 / 4)`，修到不用再修为止。第一步就是 0（没坏，或者最大耐久不到 4）时没有结果。
2. 不是材料才看是不是同一种物品，是就合起来，多给 12%。

现在是先看同种，最大耐久不到 4 时会白白吃掉整叠材料，这两处一起改正。`forge` 里「没修成、但是同一种物品，照样能改名」的那条分支只给不是材料的用：是材料、第一步又是 0 时直接没有结果。`forge` 的签名不变；`materials` 的参数从名字改成 `&Stack`，只有配方窗口在用（`crates/client/src/gui/overlay.rs`）。

### D6 物品标签

`TagBook::item` 里「先看规则表，再看原版标签表」这一段提成 `sim::commands` 里的一个函数，铁砧和 `TagBook` 都用它。`Members` 加一个列出成员的方法：规则表的照原来的次序，原版标签表是哈希集合，按编号排好再给。

`#minecraft:repairs_leather_armor` 这类只在原版标签表里，那张表第一次用到才建。`TagBook::load` 时先建好，免得第一次打开铁砧时在一刻里停一下。

世界数据包改的物品标签，铁砧看不到：合成格现在也看不到（`docs/待办.md` 第 26 条），以后一起做。

### D7 测试物品

`crates/modtest/src/testprops.rs`，`rmc_test_a` 里最后登记，别的编号不动：

| 物品 | 属性 |
|---|---|
| `alloy_ingot` | `fire_resistant` |
| `alloy_helmet` | 头盔，耐久 100，`enchantable(15)`，`repairable("rmc_test_a:alloy_ingot")`，`fire_resistant` |
| `plank_blade` | 耐久 100，`enchantable(5)`，`repairable("#minecraft:planks")` |
| `plain_blade` | 耐久 100，三样都不写，作对照 |

注册出错的场景在测试文件里自己写 `ModDef`，不进 `modtest`。

## 原版和 Horizon 对照

| 做什么 | 26.3 源码 | Horizon（`833aa39ae`） |
|---|---|---|
| 注册接口 | `world/item/Item.java` 451～474 行，`item/enchantment/Enchantable.java`、`Repairable.java`，`item/component/DamageResistant.java` | 没有能搬的：它的物品属性从 JSON 读，没有注册接口 |
| 抗不抗某种伤害 | `ItemStack.canBeHurtBy` | `horizon-client/src/item_damage.rs` 的 `stack_can_be_hurt_by`，引擎的 `blocking::listed` 已经等价，只搬 `horizon-client/src/game/items/damage_resistant_tests.rs` 的表当单元测试 |
| 修理材料 | `ItemStack.isValidRepairItem` | 搬 `horizon-items/src/properties.rs` 的 `repairable`、`item_matches`，和 `horizon-client/src/stations.rs` 的 `is_valid_repair_item` |
| 铁砧次序 | `world/inventory/AnvilMenu.java` 119～172 行 | 引擎自己的 `repair` 已经有了，只改次序和步长 |
| 掉落物 | `world/entity/item/ItemEntity.java` 275～308 行，`Entity.java` 643 行 | `horizon-client/src/game/entities/item_hurt.rs` 带生命值，和引擎的当场消失不同，只对照不搬 |

搬来的代码在文件头写明来源，和 26.3 不一样的以 26.3 为准。

## 和原版不一样的地方

都是原来就有的，这次不改：掉落物没有生命值，碰到火当场消失；铁砧不花经验、不能附魔；人形生物不磨盔甲；世界数据包的物品标签铁砧看不到。

## Risks / Trade-offs

- 修理材料从名字换成标签，可能漏掉原来能修的。两边的成员一样：`wooden_tool_materials` 和 `planks` 在规则表里是同一批，模组往 `planks` 里加木板时 `wooden_tool_materials` 跟着展开。场景「原来修得了的照旧」逐种核对。
- 名字以 `iron_`、`copper_` 这类开头、又有耐久的老模块物品，原来会碰巧能修。查过现在没有这样的物品。
- 铁砧开着时每帧都算一次结果。多的是一次组件查找和一次标签查找，不进跑分的热路径，不排跑分。
