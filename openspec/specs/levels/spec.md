# levels Specification

## Purpose

世界（原版的 `Level`）的身份：它是哪个维度、是哪种维度类型，以及几个世界里的实体怎么编号才不重。规则照原版 26.3。

## Requirements

### Requirement: 维度类型的全部字段

维度类型 SHALL 带有原版 26.3 `DimensionType` 的全部字段，SHALL 能从数据包 `dimension_type` 的 JSON 读出来。必填：`has_skylight`、`has_ceiling`、`has_ender_dragon_fight`、`coordinate_scale`、`min_y`、`height`、`logical_height`、`infiniburn`、`ambient_light`、`monster_spawn_light_level`、`monster_spawn_block_light_limit`。可缺省：`has_fixed_time`（false）、`skybox`（overworld）、`cardinal_light`（default）、`attributes`（空）、`timelines`（空）、`default_clock`（没有）。不认识的字段 SHALL 忽略。总高最多 2048（引擎的上限，原版是 4064），`min_y` 加 `height` 不超过 2032（照原版）。

#### Scenario: 读官方 jar 里的下界

- **WHEN** 读 26.3 官方 jar 的 `data/minecraft/dimension_type/the_nether.json`
- **THEN** 没有天空光，有顶，时间固定，坐标比例 8，最低 0，总高 256，`logical_height` 128，环境光 0.1，怪物生成的光照恒为 7、方块光上限 15，天空是 `none`，方向光是 `nether`，没有默认时钟

#### Scenario: 读官方 jar 里的主世界和末地

- **WHEN** 读同一个 jar 的 `overworld.json` 和 `the_end.json`
- **THEN** 主世界：最低 −64，总高 384，有天空光，没有顶，时间不固定，怪物生成的光照在 0 到 7 之间均匀取，方块光上限 0，天空 `overworld`，默认时钟 `minecraft:overworld`；末地：最低 0，总高 256，有末影龙战，时间固定，环境光 0.25，天空 `end`，默认时钟 `minecraft:the_end`

#### Scenario: 引擎自带的主世界和 jar 里的一样

- **WHEN** 拿引擎自带的 `minecraft:overworld` 和从官方 jar 读出来的比，不比 `attributes`、`timelines`
- **THEN** 每个字段都相等

#### Scenario: 少字段、超范围

- **WHEN** 拿一份对的 JSON，分别去掉 `has_skylight`、把 `coordinate_scale` 改成 0、把 `logical_height` 改得比 `height` 大、把 `monster_spawn_light_level` 改成 16、把 `monster_spawn_block_light_limit` 改成 −1、把 `skybox` 改成 `sea`
- **THEN** 每一份都读不出来，报错里含有这个维度类型的 id 和出错的字段名

### Requirement: 世界知道自己的维度

每个世界 SHALL 知道自己是哪个维度（26.3 `Level.dimension()`）和自己的维度类型（`Level.dimensionType()`）。打开存档或新建世界得到的 SHALL 是 `minecraft:overworld`，维度类型是世界预设里写的那种。发给客户端的 `login`、`respawn` 里的维度 SHALL 是玩家所在世界的。

#### Scenario: 新建的世界

- **WHEN** 用预设 `minecraft:normal` 新建世界
- **THEN** 世界的维度是 `minecraft:overworld`，维度类型的 id 是 `minecraft:overworld`，最低 −64、总高 384、有天空光

#### Scenario: 厚平地

- **WHEN** 用预设 `rmc:thick_flat` 新建世界，保存后重新打开
- **THEN** 两次的维度都是 `minecraft:overworld`，维度类型的 id 都是 `rmc:tall`，最低 0、总高 2048

#### Scenario: 发出去的维度

- **WHEN** 世界的维度是 `rmc_test:cave`，给进来的玩家做 `login` 的出生信息
- **THEN** 里面的 `dimension` 是 `rmc_test:cave`

### Requirement: 几个世界的实体不重号

几个世界 SHALL 能共用一套编号：生物、投射物、掉落物、别的物件（展示框、盔甲架、落沙等）各自在这几个世界里不重号，编号只增不重用。没有共用的世界 SHALL 照旧各从 1 数起。

#### Scenario: 两个世界轮流生成

- **WHEN** 世界甲和世界乙共用编号，依次在甲放一只牛、在乙放一只牛、在甲放一只牛
- **THEN** 三只牛的编号是 1、2、3

#### Scenario: 读档放回来的也不重

- **WHEN** 甲和乙共用编号，甲里已有两只牛；把一份存着两只猪的存档放进乙，其中第一只拴在第二只身上
- **THEN** 四只的编号互不相同，第一只猪拴着的还是第二只

#### Scenario: 掉落物和物件

- **WHEN** 甲和乙共用编号，在两边各扔出一个石头、各放一个展示框
- **THEN** 两个掉落物的编号不同，两个展示框的编号不同
