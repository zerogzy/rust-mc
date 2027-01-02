## ADDED Requirements

### Requirement: 物品自己的组件盖过默认的
一叠物品上写的 `minecraft:damage_resistant`、`minecraft:enchantable`、`minecraft:repairable` SHALL 盖过这种物品默认的，写明去掉的 SHALL 当作没有。默认的组件 MUST NOT 写进存档。

#### Scenario: 盖过和去掉
- **WHEN** 用命令给出 `rmc_test_a:alloy_helmet[enchantable={value:3}]`、`rmc_test_a:alloy_helmet[!repairable]` 和 `stick[damage_resistant={types:"#minecraft:is_fire"}]`
- **THEN** 第一件的附魔值是 3，防火和修理材料还是默认的；第二件没有修理材料；木棍有防火

#### Scenario: 默认的不进存档
- **WHEN** 把一件没改过组件的 `rmc_test_a:alloy_helmet` 存下来再读回来
- **THEN** 存下来的内容里没有这三个组件的名字，读回来三个默认组件都在

### Requirement: 铁砧的修理材料看组件
铁砧第二格的物品在第一格的 `minecraft:repairable` 里时，SHALL 每个修 `min(损坏, 最大耐久 / 4)`，修到不用再修为止，照 26.3 `AnvilMenu.createResult`；`items` SHALL 认一个标签、一种物品和一列物品。第一格没坏、或者最大耐久的四分之一取整是 0 时 SHALL 没有结果。不是修理材料的同种物品 SHALL 照旧合起来。规则 MUST NOT 看物品的名字。

#### Scenario: 用登记的物品修
- **WHEN** 掉了 60 点耐久的 `rmc_test_a:alloy_helmet`（最大 100）旁边分别放 1、3、64 个 `rmc_test_a:alloy_ingot`
- **THEN** 结果分别还差 35、0、0 点，用掉 1、3、3 个

#### Scenario: 用标签里的物品修
- **WHEN** 掉了 30 点耐久的 `rmc_test_a:plank_blade`（最大 100）旁边放 1 块橡木木板，另一次放 1 块白桦木板
- **THEN** 两次都还差 5 点，用掉 1 块

#### Scenario: 不是材料的修不了
- **WHEN** 坏了的 `rmc_test_a:plain_blade` 旁边放 `rmc_test_a:alloy_ingot`，坏了的 `rmc_test_a:plank_blade` 旁边放铁锭，没坏的 `rmc_test_a:plank_blade` 旁边放橡木木板
- **THEN** 都没有结果

#### Scenario: 原来修不了的原版盔甲
- **WHEN** 装着 `vanilla_extra`，掉了 40 点的皮革头盔配 1 个皮革，掉了 100 点的锁链头盔配 1 个铁锭，掉了 200 点的海龟壳配 1 个海龟鳞甲，掉了 40 点的皮革头盔配 1 个铁锭
- **THEN** 前三样还差 27、59、132 点，第四样没有结果

#### Scenario: 原来修得了的照旧
- **WHEN** 装着 `vanilla_extra`，把掉了一半耐久的物品各配 1 个材料：木、石、铜、铁、金、钻石剑配木板、圆石、铜锭、铁锭、金锭、钻石，铜、铁、金、钻石头盔配同样的锭和钻石，盾牌配木板，鞘翅配幻翼膜
- **THEN** 每样都修了最大耐久的四分之一（取整），用掉 1 个

#### Scenario: 命令改过的修理材料
- **WHEN** 坏了的 `iron_sword[!repairable]` 配铁锭，坏了的 `iron_sword[repairable={items:"minecraft:stick"}]` 分别配木棍和铁锭，坏了的 `iron_sword[repairable={items:["minecraft:stick","minecraft:diamond"]}]` 配钻石
- **THEN** 第一样没有结果；第二样木棍能修、铁锭不能；第三样能修

#### Scenario: 四分之一不到一点
- **WHEN** 掉了 2 点的 `rmc_test_a:plank_blade[max_damage=3]` 旁边放 5 块橡木木板
- **THEN** 没有结果，木板一块不少

#### Scenario: 材料先于合起来
- **WHEN** 掉了 100 点的 `iron_sword[repairable={items:"minecraft:iron_sword"}]` 旁边放一把没坏的铁剑；另一次第一格是掉了 100 点的普通铁剑
- **THEN** 第一次按材料修，还差 38 点；第二次合起来，一点不差

#### Scenario: 从结果格拿走
- **WHEN** 玩家在铁砧里放进掉了 30 点的 `rmc_test_a:plank_blade` 和 3 块橡木木板，拿走结果
- **THEN** 手里的剑还差 0 点，第二格剩 1 块木板

#### Scenario: 配方窗口的铁砧页
- **WHEN** 装着 `vanilla_extra`，打开配方窗口的铁砧页
- **THEN** 有皮革头盔配皮革的一条，没有皮革头盔配铁锭的；铁镐配铁锭的那条还在

### Requirement: 掉落物烧不烧看组件
掉在火、灵魂火里的物品 SHALL 在 `minecraft:damage_resistant` 抗 `in_fire` 时留着，否则烧掉。掉在岩浆、装岩浆的炼药锅里的 SHALL 在抗 `in_fire` 或者 `lava` 时留着，否则烧掉（26.3 `ItemEntity.fireImmune`、`Entity.lavaHurt`）。规则 MUST NOT 看物品的名字。

#### Scenario: 防火的不烧
- **WHEN** 把 `rmc_test_a:alloy_ingot` 和 `rmc_test_a:plain_blade` 分别扔进火、灵魂火、岩浆和装岩浆的炼药锅，走 20 刻
- **THEN** 四处的 `alloy_ingot` 都还在，`plain_blade` 都没了

#### Scenario: 命令加上和去掉
- **WHEN** 把 `stick[damage_resistant={types:"#minecraft:is_fire"}]`、`rmc_test_a:alloy_ingot[!damage_resistant]` 和 `stick[damage_resistant={types:"#minecraft:is_explosion"}]` 分别扔进火和岩浆，走 20 刻
- **THEN** 第一样都还在，后两样都没了

#### Scenario: 只抗其中一种
- **WHEN** 把 `stick[damage_resistant={types:"minecraft:in_fire"}]` 和 `stick[damage_resistant={types:"minecraft:lava"}]` 分别扔进火和岩浆，走 20 刻
- **THEN** 前一样在火和岩浆里都还在；后一样在岩浆里还在，在火里没了

### Requirement: 穿着的装备抗得住的伤害不掉耐久
玩家挨打时，穿着的装备的 `minecraft:damage_resistant` 抗这种伤害的 SHALL 不掉耐久，别的 SHALL 照旧掉（26.3 `LivingEntity.doHurtEquipment`）。`types` SHALL 认一个标签、一种伤害和一列伤害。

#### Scenario: 防火的头盔
- **WHEN** 玩家戴着 `rmc_test_a:alloy_helmet`，穿着能掉耐久的普通胸甲，先后受岩浆、火、岩浆块和仙人掌的伤害各一次
- **THEN** 前三次头盔不掉耐久、胸甲每次都掉，仙人掌那次两件都掉

#### Scenario: 一种和一列
- **WHEN** 头盔写 `damage_resistant={types:"minecraft:cactus"}`，胸甲写 `damage_resistant={types:["minecraft:cactus","minecraft:lava"]}`，先后受仙人掌和岩浆的伤害各一次
- **THEN** 仙人掌那次两件都不掉，岩浆那次只有头盔掉

### Requirement: 附魔值从组件来
按等级附魔 SHALL 用物品的 `minecraft:enchantable` 的值，没有这个组件的 SHALL 一个附魔也挑不出来（26.3 `EnchantmentHelper.selectEnchantment`）。模组登记的物品 SHALL 和原版物品一样。

#### Scenario: 战利品表按等级附魔
- **WHEN** 数据包里有一种能附在 `rmc_test_a:alloy_helmet` 和 `rmc_test_a:plain_blade` 上的附魔，战利品表用 `enchant_with_levels` 按 30 级各出 20 件
- **THEN** `alloy_helmet` 件件带这种附魔，`plain_blade` 一件都没有
