## MODIFIED Requirements

### Requirement: enchant 命令

`enchant <目标> <附魔> [等级]` SHALL 有原版的语法树和权限。能用的是登记了的附魔（能力 `enchantments`）：没装打开原版附魔的模组时注册表里没有原版的，任何原版附魔名 SHALL 报 `argument.resource.not_found`。登记了的 SHALL 照 `EnchantCommand` 判断等级、手里有没有东西、合不合适，补全 SHALL 列出它们。反馈里写的物品 SHALL 是稀有度的颜色，附了魔的照 `ItemStack.getRarity`：普通、少见变稀有，稀有变史诗（`ItemStack.getDisplayName`）。

#### Scenario: 没有这个附魔

- **WHEN** 没装 `vanilla_extra`，执行 `enchant @s sharpness 2`
- **THEN** 报 `argument.resource.not_found`，手里的东西不变

#### Scenario: 语法

- **WHEN** 解析 `enchant @s`
- **THEN** 报命令不完整

#### Scenario: 附上原版的附魔

- **WHEN** 装着 `vanilla_extra`，手拿铁剑执行 `enchant @s sharpness 2`
- **THEN** 返回 1，铁剑的 `minecraft:enchantments` 是 `{"minecraft:sharpness":2}`

#### Scenario: 附不上

- **WHEN** 装着 `vanilla_extra`，手拿锋利 2 的铁剑，依次执行 `enchant @s sharpness 6`、`enchant @s smite 1`、`enchant @s efficiency 1`
- **THEN** 依次报 `commands.enchant.failed.level`（6、5）、`commands.enchant.failed.incompatible`、`commands.enchant.failed.incompatible`，铁剑不变

#### Scenario: 补全

- **WHEN** 登记了锋利、亡灵杀手、效率三种，补全 `enchant @s ` 和 `enchant @s minecraft:sh`
- **THEN** 前一个列出这三种的完整 id，后一个只有 `minecraft:sharpness`

#### Scenario: 反馈的颜色

- **WHEN** 依次执行 `give @s iron_sword`、`give @s iron_sword[enchantments={sharpness:5}]`
- **THEN** 反馈里的铁剑依次是 0xFFFFFF、0x55FFFF
