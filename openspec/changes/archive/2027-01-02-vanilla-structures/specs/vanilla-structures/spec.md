## MODIFIED Requirements

### Requirement: 读数据包和模组 jar 里的结构

建 `minecraft:normal` 的生成器时 SHALL 读官方 jar、装上的模组 jar、世界目录 `datapacks/` 下的包里的结构数据，后面的盖前面的同名文件。数据包和模组 jar 里定义的结构集 SHALL 启用；只在官方 jar 里定义的结构集，模组用 `Registrar::enable_structure_sets` 点了名的 SHALL 启用，没点名的 SHALL NOT 启用。点了名而数据里没有的写警告、跳过。类型是 `minecraft:jigsaw`、`minecraft:shipwreck`、`minecraft:buried_treasure` 的有起点，别的类型抽到时没有起点。读不出来的文件写警告、跳过它和引用它的，世界照样能开。没有别的包、也没有点名的结构集时 SHALL NOT 读结构数据。

#### Scenario: 数据包的结构集启用，官方的不启用

- **WHEN** 带着测试数据包（`crates/world/tests/data/structures-pack`，十个读得进来的结构集）建生成器
- **THEN** 启用的结构集正好是数据包里的十个；`minecraft:villages` 等官方结构集都不在里面，但数据包引用的官方模板池 `minecraft:empty` 读得到

#### Scenario: 坏文件不挡住世界

- **WHEN** 数据包里一个结构的 JSON 写坏了
- **THEN** 生成器建得出来，警告里有这个文件的名字，引用它的结构集不启用，别的结构集照常

#### Scenario: 没有包时不读

- **WHEN** 没有装模组 jar、世界里没有数据包
- **THEN** 生成器没有结构数据，`structures` 对任何区块都是没有

#### Scenario: 模组点名官方的结构集

- **WHEN** 没有数据包，登记处点名 `minecraft:villages` 和不存在的 `minecraft:nope`，建生成器；另外带着测试数据包再建一个
- **THEN** 前一个启用的正好是 `minecraft:villages`，警告里有 `minecraft:nope`；后一个启用的是数据包的十个加 `minecraft:villages`

#### Scenario: 还不支持的类型

- **WHEN** 登记处点名 `minecraft:igloos`，对一个选址选中的雪原区块算起点
- **THEN** 没有起点，也没有报错；`minecraft:igloo` 仍在 `all_structure_ids` 里
