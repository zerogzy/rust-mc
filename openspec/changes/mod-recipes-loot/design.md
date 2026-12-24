# Design

## Context

- 规则表 `sim::rules::Rules` 启动时从 `data/*.json` 和模组 jar 建一次（`rules::build`）。jar 的内容在 `rules/jar.rs` 里转成内部写法。`Rules::drops` 是方块掉落的唯一入口；`Loot` 结构体在四个 crate 的测试里按字段构造，字段不能加。
- 熔炉的配方只有一张 `smelt` 表；高炉、烟熏炉烧什么是 `smelt_in` 按物品名字猜的。
- 模组生物死亡时 `Mobs::loot_table` 在模组类型那里直接返回。
- 对照的源码（只读）：`reference/原版源码-26.3`（下称原版）、`reference/NeoForge-26.3`（commit `4dfee609`）。
- 引擎没有附魔、数据组件、经验、幸运、随机序列。

试点 jar 里的数量（2026-12-24 用脚本数的，`rust-mc-wt\jars\`）：

| jar | 切石 | 方块战利品表 | 旧键里的 `survives_explosion` | 旧键里的 `set_count` + `explosion_decay` + `block_state_property` |
|---|---|---|---|---|
| bridges 3.1.2 | 68 | 157 | 0 | 0 |
| doors 1.1.5 | 0 | 294 | 0 | 0 |
| fences 1.2.1 | 56 | 198 | 198 | 0 |
| furniture 3.4.2 | 0 | 776 | 0 | 0 |
| lights 1.1.5 | 0 | 145 | 0 | 4 |
| paths 1.1.1 | 304 | 317 | 265 | 52 |
| roofs 2.3.3 | 388 | 633 | 0 | 5 |
| stairs 1.0.2 | 144 | 210 | 0 | 0 |
| trapdoors 1.1.5 | 0 | 224 | 224 | 0 |
| windows 2.4.3 | 0 | 346 | 0 | 0（34 张用旧键的 `match_tool`） |

切石合计 960 条。门的 294 张表用的是 26.3 的新键（`condition` 里 `survives_explosion`，条目上 `match_block` 要 `half=lower`），别的还是旧键。所有表都是一池一条目，没有 `neoforge:conditions`，没有实体表（Waddles 的在 `loot_tables/`，读不到）。

## Goals / Non-Goals

**Goals**：`docs/冲刺.md` 的 `mod-recipes-loot` 小节点名的每一样。

**Non-Goals**（逐条进 `debt.md`）：

1. 产出带数据组件的配方（引擎没有数据组件）。
2. 高炉、烟熏炉（`docs/总纲/内容取舍.md`：熔炉只留一种）、锻造台、酿造台、`crafting_transmute`、各种 `crafting_special_*`：没有机器或没有对应的数据，照旧写警告。
3. 烧炼配方的 `experience`：引擎没有经验，读了不用。
4. 自定义配方类型不进配方书和配方查看界面，不同步到客户端。
5. 战利品函数里和附魔、组件、地图、药水、旗帜、书有关的；条件里 `entity_properties`、`location_check`、`weather_check`、`time_check`、`damage_source_properties` 等：用到的表写警告、不掉东西。
6. 数值提供器只做 `constant`、`uniform`、`binomial`、`from_float`、`from_int`、`add`、`mul`、`min`、`max`、`sub`；其余写警告。
7. 条件、函数、数值、表写成注册表引用（`"condition": "ns:id"`、`predicate/`、`item_modifier/` 目录）。
8. `neoforge:conditions`（按条件加载）：带它的配方和战利品文件写警告跳过。
9. 原版表里的写法不动（`data/rules.json` 的内部写法照旧）；jar 往 `data/minecraft/loot_table/` 放的方块表照旧能盖掉原版的。
10. 箱子、钓鱼、礼物这类战利品表没有掷的地方，只能被嵌套和 `neoforge:add_table` 引用。

## Decisions

### D1 配方类型的接口

```rust
pub trait Recipe: Send + Sync + 'static {
    fn matches(&self, input: &[Slot]) -> bool;   // Recipe.matches
    fn assemble(&self, input: &[Slot]) -> Slot;  // Recipe.assemble
}
let t: RecipeType<Crush> = r.recipe_type("crushing");              // RecipeType.register
r.recipe_serializer("crushing", t, |json, cx| Ok(Crush { .. }));   // RecipeSerializer 的 codec
rules().recipes(t)            // -> &[RecipeHolder<Crush>]，id 加内容
rules().recipe_for(t, input)  // getRecipeFor：第一条对得上的
rules().recipe_by_id(t, id)   // byKey
```

- `cx` 是 `RecipeCx`：`ingredient(&Value)` 照 `Ingredient.CODEC` 解析成物品列表，`result(&Value)` 照 `ItemStackTemplate`。和内置类型用同一份代码。
- 登记的东西放在 `DataTypes`，由 `Built::install` 装进全局（和物品行为一样）。`rules::build(jars)` 用全局的；测试用 `rules::build_with(jars, &types)`。
- 解析返回错误的，写一条含配方 id 和错误的警告，跳过这一条。用到砍掉的原版物品的（现有的 `Fail::Cut`）照旧不写警告。
- 先后：jar 按文件名排，jar 里按路径排（现有 `data_files` 的顺序），保证确定。
- 序列化器和类型分开注册，一个类型可以有几个序列化器。`type` 找的是序列化器的 id。

### D2 切石机和炉子

- `stonecutting`（`StonecutterRecipe`、`SingleItemRecipe.simpleMapCodec`）：`ingredient`、`result`。追加在 `cut` 表里已有配方的后面，切石机界面、背包的切石卡、配方查看界面都从 `Rules::cut` 拿，不用改。
- `smelting`、`blasting`、`smoking`、`campfire_cooking`（`AbstractCookingRecipe.cookingMapCodec`）：`cookingtime` 必须有（26.3 是 `fieldOf`，没有默认值），`category`、`group` 可缺。
- jar 的烧炼配方另放一张表，键是（炉子，物品），不混进 `smelt`。查的先后：先原有的，再 jar 的。`smelting` 的只有熔炉能烧，`campfire_cooking` 的只有营火能烤。`blasting`、`smoking` 的机器方块没有注册，按"没有对应机器的照旧写警告"跳过；只有高炉配方的材料因此烧不了，要不要并进熔炉提给用户定。代码按炉子的方块有没有注册来判断，以后有了高炉不用再改。
- 产出多于 1 个：熔炉照 `AbstractFurnaceBlockEntity`，剩余空间放得下整份才烧，烧完加整份；营火一次掉整份。别的用 `Rules::smelt`、`campfire` 的机器（背包熔炼卡、煎锅等）不认 jar 的烧炼配方，记进 `debt.md`。
- `Recipe`（配方书的一条）加字段 `station: Option<&'static str>`，写明只归哪种炉子；配方书和配方查看界面按它分。

### D3 战利品表的键：照 26.3，旧键基本不起作用

原版 `LootPool.CODEC`、`LootPoolEntryContainer.commonFields`、`LootItemConditionalFunction.commonFields` 的键是 `condition`（一个）和 `modifier`（一个，或一个列表，列表即 `SequenceFunction`）；条件和函数的种类写在 `type`（`dispatch` 的默认键）。`conditions`、`functions` 不在编解码器里，`RecordCodecBuilder` 忽略不认识的键；NeoForge 的补丁没有加兼容，它自己生成的数据也是新键。`block_state_property` 这个名字在 26.3 里也没有了，换成 `match_block`（`blocks`、`state`）。

用户定过移植模组照目标版本的实际行为，失效的也照搬，所以：

- 试点 jar 用到的旧写法照 26.3 忽略，不写警告：旧 `conditions` 里的 `survives_explosion`、`block_state_property`，旧 `functions` 里的 `set_count`、`explosion_decay`。结果：双层台阶掉 1 个。
- 现行规格 `mod-resources`「方块战利品表」有两个场景断言了旧键的行为：旧键的 `match_tool` 照 `ItemPredicate` 算；旧键的 `random_chance` 让整张表不掉东西并写警告。放宽场景要用户同意，所以旧键里 `match_tool` 照旧算，其余没点名的种类照旧写警告、不掉东西。这和 26.3 不一致，试点 jar 碰不到，提给用户定。
- 同一个场景的文字是"一张方块战利品表用了条件 `minecraft:random_chance`"，没有分新旧键。所以方块表里新键的 `random_chance` 也先不支持，实体表和全局修改器里支持。提给用户定。

### D4 战利品的实现

新文件 `crates/sim/src/loot.rs`，解析成有类型的结构，不走内部 json 写法：

- `Table { pools, modifier }`、`Pool { entries, condition, modifier, rolls, bonus_rolls }`。`rolls` 必须有。
- 掷的先后照 `LootPool.addRandomItems`、`addRandomItem`：先查池的条件，再算次数；每次把条目展开成候选（`expand`），权重 `max(floor(weight + quality × luck), 0)`，幸运是 0；只有一个候选时不取随机数，多个时按 `nextInt(总权重)`。
- 条目：`item`、`empty`、`tag`（`items`、`expand`）、`loot_table`（`value`、`expand`）、`alternatives`、`sequence`、`group`。`dynamic`、`slots` 写警告。
- 函数：`set_count`（`count`、`add`）、`explosion_decay`、`limit_count`、`furnace_smelt`、`discard`、`sequence`、`set_item`；`apply_bonus`、`enchanted_count_increase` 按等级 0 算（`apply_bonus` 没有工具时原样返回；`binomial_with_bonus_count` 等级 0 仍掷 `extra` 次）。
- 条件：`inverted`、`any_of`、`all_of`、`random_chance`（见 D3）、`random_chance_with_enchanted_bonus`（按没有附魔算，用 `unenchanted_chance`）、`killed_by_player`、`match_block`（`blocks`、`state`；`nbt`、组件不支持）、`match_tool`、`survives_explosion`、`table_bonus`（取第 0 项）、`neoforge:loot_table_id`。
- 出来的堆按最大堆叠数拆开（`createStackSplitter`），数量 0 的丢掉。
- 嵌套的表用栈记着，绕回来时写警告、那一层不掉（`pushVisitedElement`）。
- 用到不支持的写法的表整张不掉东西，写一条含表名和那个写法的警告（和现行规格一致；26.3 解析失败也是整张表没有）。

### D5 爆炸半径

`ExplosionCondition`、`ApplyExplosionDecay` 只在有爆炸半径时起作用，概率 `1 / 半径`。原版只有 `DESTROY_WITH_DECAY` 才带半径：`TNT_EXPLOSION_DROP_DECAY` 默认 false，方块和生物的爆炸默认 true。引擎的爆炸走 `Edits::explode_with`（mod-effects-particles D8），`ExplosionInteraction` 是 `Block`、`Mob` 的带半径，`Tnt` 不带。那边对 `Block`、`Mob` 炸出来的每堆东西统一按 `1 / 威力` 衰减，因为原有的掉落表没有爆炸条件；按 jar 的表掷的方块由表里的条件决定，不再统一衰减，否则衰减两次。

### D6 掉落入口

`Loot` 不加字段。`Rules::drops(c)` 照旧，多一个 `Rules::drops_exploded(c, radius)`。查的先后：jar 的表（按方块名），再原有的表；最后过全局修改器。没有 jar 表、没有修改器时只多两次判空。

### D7 模组实体

照 `LivingEntity.dropAllDeathLoot`：幼年的不掉（`shouldDropLoot`），登记了不掉的不掉；其余掷 `<命名空间>:entities/<路径>`，上下文里有是不是玩家打死的。缰绳和鞍照旧先掉，生物掉落事件照旧在后面触发、带上掷出来的东西。启动时没有这张表的写警告（现有场景），有表的不写。

### D8 全局战利品修改器

照 `LootModifierManager`：读 `data/<命名空间>/loot_modifiers/<路径>.json`，每个文件一个修改器，`type` 找登记的种类；`priority` 缺省 1000，大的先做，一样大的 26.3 不定先后，这里按 id 排。`condition` 由框架查，不过就跳过（`LootModifier.apply`）。26.3 不读 `global_loot_modifiers.json` 清单；有这个文件时它被当成一个修改器解析，没有 `type`，写错误跳过。

```rust
pub trait LootModifier: Send + Sync + 'static {
    fn apply(&self, loot: Vec<Stack>, cx: &mut LootCx) -> Vec<Stack>;  // doApply
}
r.loot_modifier("double", |json, cx| Ok(Double { .. }));
```

- `LootCx` 能查：表的 id、方块、工具、是不是玩家打死的；能取随机数、掷另一张表（`roll_table`，不过修改器，照 `AddTableLootModifier`）。
- 自带 `neoforge:add_table`。
- 过修改器的：所有方块掉落（表 id 是 `<命名空间>:blocks/<路径>`，原版方块也是）、模组实体的掉落、原有生物的掉落（`minecraft:entities/<名字>`，只过战利品表那一段，不含缰绳和鞍）。
- 修改器 panic：照 `CommonHooks.modifyLoot`，记一条含修改器 id 和表 id 的错误，用它之前的列表接着做下一个。

### D9 测试手段

- 场景测试 `crates/sim/tests/scenario_mod_recipes.rs`、`scenario_mod_loot.rs`：假 jar 用 `zip` 在 `rmc-test-` 临时目录现场拼（照 `scenario_mod_resources.rs`），测试模组写在测试文件里。CI 能跑。
- 试点 jar：`crates/sim/tests/jar_recipes_loot.rs`，读 `run/mods/` 里 8 个 jar，按各 jar 的战利品表和配方产出现场登记同名的方块物品（这些模组还没有 Rust 移植版），建规则表核对数量。读本机文件，进 `tools/ci/test.ps1` 的清单；缺 jar 直接失败。
- 切石机界面在客户端单元测试层看。没有移植版的 Macaw jar 要等兼容桥合回才能在游戏里截图；合回了就加拍一张切石机，没合回记进 `debt.md`。

### D10 砍线

2026-12-25 05:00 还没开始的组整组砍掉：先砍第 5 组（全局修改器），再砍第 4 组（实体）。第 1～3 组和收尾不砍。

## Risks / Trade-offs

- [换掉 jar 战利品表的解析，可能弄坏窗户、家具] → `scenario_mod_resources`、`mcwwindows`、`mcwfurnitures` 的现有测试一条不改，全部要过。
- [双层台阶只掉 1 个，看着像错] → 是 26.3 的实际行为，写进收尾说明提给用户。
- [`Rules::drops` 在挖方块和爆炸的热路径上] → 没有 jar 表和修改器时只判空；收尾和 main 对照跑一次。
