# structure-templates Specification

## Purpose

TBD - created by archiving change structure-jigsaw. Update Purpose after archive.

## Requirements

### Requirement: 读结构模板

引擎 SHALL 能读 gzip 压缩的 NBT 结构模板（照 26.3 `StructureTemplate.load`）：尺寸、一个或多个调色板、方块、方块实体数据、实体数据。调色板 SHALL 同时认 26.3 的 `id` / `properties` 和老写法 `Name` / `Properties`。方块实体和实体的数据原样带着，不解释；例外是 `DataVersion` 早于 4885 的模板里床的数据照原版的数据修复去掉。方块的顺序 SHALL 照原版 `buildInfoList`：整方块、其他方块、带数据的方块三段，每段按 y、x、z 排。

#### Scenario: 两种写法读出来一样

- **WHEN** 同一个模板分别用 `{id:"minecraft:oak_stairs",properties:{facing:"east"}}` 和 `{Name:"minecraft:oak_stairs",Properties:{facing:"east"}}` 写调色板
- **THEN** 两次读出来的方块清单逐项相同，楼梯的状态是 `facing=east`，没写的属性取默认值

#### Scenario: 认不出的方块当空气

- **WHEN** 调色板里有 `minecraft:no_such_block`
- **THEN** 用到它的方块是 `minecraft:air`，读取成功

#### Scenario: 认不出的属性和值

- **WHEN** 调色板写 `minecraft:oak_stairs`，属性里有不存在的 `foo=1` 和不合法的 `facing=up`，另有合法的 `half=top`
- **THEN** 状态是 `half=top`，`facing` 是默认的 `north`

#### Scenario: 老数据包里改过名的方块

- **WHEN** 模板的 `DataVersion` 是 3465，调色板里有 `minecraft:grass`、`minecraft:chain`，拼图方块的 `final_state` 是 `minecraft:grass`
- **THEN** 读出来是 `minecraft:short_grass`、`minecraft:iron_chain`，`final_state` 是 `minecraft:short_grass`

#### Scenario: 老数据包里的床

- **WHEN** 模板里一张白色的床带 `{id:"minecraft:bed"}`，另有一个不带数据的橡木楼梯，`DataVersion` 分别是 3465 和 5023
- **THEN** 3465 的床没有数据，和楼梯一起按 y、x、z 排；5023 的床带着数据，排在最后

#### Scenario: 太老的模板

- **WHEN** 数据包里有一个 `DataVersion` 是 2230 的模板
- **THEN** 照样读得出来，警告里写明这个模板和文件路径

#### Scenario: 方块实体和实体的数据原样带着

- **WHEN** 模板里一个箱子带 `{LootTable:"t:x",Custom:7L}`，一个实体带 `{id:"minecraft:cow",Health:5f}`
- **THEN** 读出来的数据和写进去的逐项相同（类型也相同）

#### Scenario: 坏文件不崩

- **WHEN** 分别读：不是 gzip 的文件、截断的 gzip、长度字段写成 2147483647 的 NBT、嵌套 600 层的 NBT
- **THEN** 每一个都返回错误，不崩溃、不分配超过文件本身几倍的内存

#### Scenario: 官方 jar 的模板全部读得出来

- **WHEN** 读官方 26.3 jar 的 1511 个结构模板和 Katter's Structures 的 1380 个结构模板
- **THEN** 没有一个报错；每个模板的尺寸、调色板数、方块清单的哈希和原版 `StructureTemplate` 导出的一致

### Requirement: 旋转

位置、包围盒、方块状态 SHALL 照 26.3 `StructureTemplate.transform`、`getBoundingBox`、`BlockState.rotate` 旋转。

#### Scenario: 位置和包围盒

- **WHEN** 尺寸 3×2×5 的模板放在 (10, 64, 20)，分别转 0°、顺时针 90°、180°、逆时针 90°
- **THEN** 包围盒依次是 (10,64,20)～(12,65,24)、(6,64,20)～(10,65,22)、(8,64,16)～(10,65,20)、(10,64,18)～(14,65,20)

#### Scenario: 每个方块状态的旋转

- **WHEN** 对 26.3 全部方块的全部状态各做三种旋转
- **THEN** 每个方块的结果和原版 `BlockState.rotate` 导出的一致

### Requirement: 处理器

引擎 SHALL 实现 26.3 注册的全部结构处理器、规则判断、位置判断、方块实体改写，处理的顺序照 `StructureTemplate.processBlockInfos`，随机数照原版的种子和取数次序。世界里原有的方块、地面高度由调用方提供。

#### Scenario: 每种处理器

- **WHEN** 测试数据包对 `block_ignore`、`block_rot`、`rule`、`capped`、`gravity`、`protected_blocks`、`lava_submerged_block`、`blackstone_replace`、`block_age`、`jigsaw_replacement`、`nop` 各有一个处理器列表，在同一个模板、同一个位置上跑
- **THEN** 每个列表输出的方块清单（位置、状态、数据）和原版导出的一致

#### Scenario: 官方和数据包的处理器列表

- **WHEN** 对官方 jar 的 40 个处理器列表和 Katter's 的 12 个，各取用到它的模板，在 4 个位置、4 种旋转下处理
- **THEN** 输出的方块清单的哈希和原版导出的一致

#### Scenario: 处理器列表的两种写法

- **WHEN** 模板池元素的 `processors` 分别写成 id、`{"processors":[...]}`、`[...]`
- **THEN** 三种都能用，内容相同时输出相同

#### Scenario: 不认识的处理器

- **WHEN** 一个处理器列表文件里 `processor_type` 是 `nobody:thing`
- **THEN** 加载成功，有一条警告同时含 `nobody:thing` 和这个文件的路径；用到这个列表的模板池不登记，别的照常
