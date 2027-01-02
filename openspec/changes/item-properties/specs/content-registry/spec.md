## ADDED Requirements

### Requirement: 登记物品时写防火、附魔值和修理材料
模组 SHALL 能在物品属性里写防火、附魔值和修理材料（一种物品或一个物品标签），照 26.3 `Item.Properties` 的 `fireResistant`、`enchantable`、`repairable`。写了的 SHALL 成为这种物品默认的 `minecraft:damage_resistant`、`minecraft:enchantable`、`minecraft:repairable` 组件，没写的 SHALL 没有。附魔值不是正数、修理的物品没有注册时 SHALL 启动失败；修理的标签不存在时 SHALL 照常启动，当作没有成员。

#### Scenario: 写了的成为默认组件
- **WHEN** `rmc_test_a:alloy_helmet` 登记时写了防火、附魔值 15、用 `rmc_test_a:alloy_ingot` 修，`rmc_test_a:plank_blade` 写了附魔值 5、用 `#minecraft:planks` 修
- **THEN** `alloy_helmet` 的三个组件是 `{types:"#minecraft:is_fire"}`、`{value:15}`、`{items:"rmc_test_a:alloy_ingot"}`；`plank_blade` 的后两个是 `{value:5}`、`{items:"#minecraft:planks"}`，没有 `minecraft:damage_resistant`

#### Scenario: 没写的没有
- **WHEN** `rmc_test_a:plain_blade` 登记时只写了耐久
- **THEN** 三个组件它都没有

#### Scenario: 原版物品照官方的
- **WHEN** 查铁剑和木棍默认的三个组件
- **THEN** 铁剑的附魔值是 14，修理材料是 `#minecraft:iron_tool_materials`，没有防火；木棍三个都没有

#### Scenario: 附魔值不是正数
- **WHEN** 测试模组登记物品 `rmc_test_a:bad`，附魔值分别写 0 和 -1
- **THEN** 两次都启动失败，报错里有 `rmc_test_a:bad` 和写的数值

#### Scenario: 修理的物品没有注册
- **WHEN** 测试模组的物品 `rmc_test_a:blade` 写用 `rmc_test_a:missing` 修，没有模组注册它
- **THEN** 启动失败，报错里有 `rmc_test_a:blade` 和 `rmc_test_a:missing`

#### Scenario: 修理的物品由后面的模组注册
- **WHEN** `rmc_test_a` 的物品写用 `rmc_test_b:ingot` 修，`rmc_test_b` 排在它后面，注册了这个物品
- **THEN** 启动成功，这种物品的修理材料是 `rmc_test_b:ingot`

#### Scenario: 修理的标签不存在
- **WHEN** 测试模组的物品写用 `#rmc_test_a:nothing` 修，没有这个标签
- **THEN** 启动成功，这种物品的修理材料仍是 `#rmc_test_a:nothing`
