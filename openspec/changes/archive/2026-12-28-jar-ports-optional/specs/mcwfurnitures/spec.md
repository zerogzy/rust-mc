## MODIFIED Requirements

### Requirement: 模组和柜台方块注册

模组列表里 SHALL 有 `mcwfurnitures`，默认不装，版本 `3.4.2`。它 SHALL 注册 96 个柜台方块和同名的方块物品，名字是 `mcwfurnitures:<木头><后缀>`，木头 24 种、后缀 4 种（`_counter`、`_drawer_counter`、`_double_drawer_counter`、`_cupboard_counter`）。硬度 2.0、爆炸抗性 2.3，属性照 jar 的 `BlockInit`（只有 `oak_` 开头的 4 个带 `noOcclusion`）。方块状态、模型、贴图、战利品表、名字 SHALL 从 `run/mods/` 里这个模组的 jar 读。创造模式物品栏 SHALL 有它的一页，标题翻译键 `itemGroup.mcwfurnitures`。

#### Scenario: 模组列表里有它

- **WHEN** 带 `--mods mcwfurnitures` 启动
- **THEN** 模组列表里有 id 是 `mcwfurnitures`、版本是 `3.4.2` 的一项

#### Scenario: 96 个方块和方块物品都查得到

- **WHEN** 启动完成，按 24 种木头（`acacia`、`birch`、`cherry`、`crimson`、`dark_oak`、`jungle`、`mangrove`、`oak`、`pale_oak`、`poplar`、`spruce`、`warped`，和它们各自带 `stripped_` 前缀的名字）乘 4 种后缀拼出 96 个名字逐个查
- **THEN** 每个名字都查得到方块，也查得到同名的物品，物品放下去是这个方块；其中有 `mcwfurnitures:oak_counter`、`mcwfurnitures:stripped_pale_oak_double_drawer_counter`、`mcwfurnitures:warped_cupboard_counter`

#### Scenario: 硬度和爆炸抗性

- **WHEN** 查 `mcwfurnitures:oak_counter` 和 `mcwfurnitures:crimson_cupboard_counter` 的方块属性
- **THEN** 两个的硬度都是 2.0，爆炸抗性都是 2.3

#### Scenario: 资源从 jar 读

- **WHEN** `run/mods/` 里有 `mcw-furniture-3.4.2-mc26.3neoforge.jar`，启动完成
- **THEN** 96 个方块各自的方块状态文件、它引用的模型和贴图、战利品表都读到了，`mcwfurnitures:oak_counter` 的英文名字和 jar 里 `en_us.json` 的 `item.mcwfurnitures.oak_counter` 相同（jar 的方块物品用默认 `Item.Properties`，语言文件里柜台只有 `item.` 开头的键）

#### Scenario: 创造模式物品页

- **WHEN** 打开创造模式物品栏
- **THEN** 有一页的标题翻译键是 `itemGroup.mcwfurnitures`，里面正好是这 96 个方块物品，先后顺序和 jar 里 `TabInit` 列它们的先后一样
