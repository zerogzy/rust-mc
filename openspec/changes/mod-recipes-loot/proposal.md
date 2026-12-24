# Proposal

## Why

模组 jar 里的配方现在只认有序、无序合成，别的类型一律写警告跳过：Macaw 系列 5 个 jar 的 960 条切石机配方全都用不上，模组也没有办法登记自己的配方类型。方块战利品表每池只认一条 `minecraft:item`，条件只认 `match_tool`，函数一个都不认；带函数的表整张不掉东西，小径、屋顶、灯三个 jar 的 61 种台阶挖了什么都没有。模组实体的战利品表、NeoForge 的全局战利品修改器完全没有。

这是三天冲刺（`docs/冲刺.md`）第三波的第一个变更，范围见那里的 `mod-recipes-loot` 小节。

## What Changes

- 配方类型和序列化器的注册（照 `RecipeType`、`RecipeSerializer`）：jar 里 `data/<命名空间>/recipe/` 的 json 按 `type` 交给登记的序列化器解析，模组代码按类型查配方。
- jar 里的原版配方类型接上引擎里有的机器：切石机、熔炉、高炉、烟熏炉、营火。引擎里没有的机器（锻造台、酿造台）照旧写警告。
- 战利品表换成照 26.3 写的一套：多条目按权重抽、组合条目、嵌套的表、数值提供器、函数、条件，读 26.3 的键（`condition`、`modifier`，种类写在 `type` 里）。
- 模组实体死亡时按 jar 的 `loot_table/entities/` 掉东西。
- 全局战利品修改器（照 `IGlobalLootModifier`、`LootModifierManager`）：读 `data/<命名空间>/loot_modifiers/`，模组登记修改器的种类；自带 `neoforge:add_table`。

和 `docs/冲刺.md` 写的不一样、照 26.3 源码定的两处（见 design.md D3、D8）：

- 试点 jar 的条件和函数写在 1.21 的旧键 `conditions`、`functions` 里，26.3 的编解码器不认这两个键，忽略它们。所以双层台阶挖掉只掉 1 个，不是 2 个。
- 26.3 不读 `global_loot_modifiers.json` 这份清单，直接读 `loot_modifiers/` 目录下的每个文件。

不做的见 design.md 的 Non-Goals，记进 `debt.md`。

## Capabilities

### New Capabilities

- `mod-recipes`：模组配方类型的注册、解析、查询；jar 里切石机、熔炉一族、营火的配方。
- `mod-loot`：jar 里战利品表的写法（条目、数值、函数、条件）、模组实体的战利品、全局战利品修改器。

### Modified Capabilities

没有（`docs/冲刺.md` 临时例外第 6 条）。现有规格里有两句和本变更对不上，冲刺后要改，记进 `debt.md`：`mod-resources`「合成配方」的"其他类型的配方 SHALL 跳过"，`entity-types`「掉落」的"本变更不读模组实体的战利品表"。两处的场景都还成立。

## Impact

- `crates/sim`：新文件 `loot.rs`、`recipes.rs`、`hooks/data.rs`；改 `rules.rs`、`rules/jar.rs`、`level.rs`（掉落、熔炉、营火）、`mob/mod.rs`（模组实体的掉落）、`hooks/mod.rs`、`hooks/entity.rs`。
- `crates/modapi`：重新导出。`crates/client`：配方书和配方查看界面按炉子分配方。
- 没有模组 jar、没有登记修改器时，原版和老模块的配方、掉落逐项不变。存档格式不变。
