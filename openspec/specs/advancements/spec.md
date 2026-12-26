# advancements Specification

## Purpose

进度系统：从官方 jar、模组 jar 和数据包读进度，玩家做的事触发条件，完成时给奖励、在聊天栏和右上角说一声；随存档；`advancement` 命令，选择器和谓词里的进度条件。

## Requirements

### Requirement: 读进度文件

引擎 SHALL 从官方 jar、模组 jar 和启用的数据包读 `data/<名字空间>/advancement/` 下的 json，后面的盖掉前面的。写法照原版 26.3：`parent`、`display`、`rewards`、`criteria`、`requirements`；没写 `requirements` 时每条都要达成。写错的 SHALL 不载入，并给出原因。父进度不存在的 SHALL 能按 id 找到，但不在树里。

#### Scenario: 载入

- **WHEN** 数据包里有进度 `t:a`，再有 `parent` 是 `t:a` 的 `t:b`，执行 `advancement grant @s from t:a`
- **THEN** 两个都完成了

#### Scenario: 写错的

- **WHEN** 进度没有 `criteria`、`requirements` 里的名字和 `criteria` 对不上、触发器的名字不存在、根进度有 `display` 却没有 `background`，各一份
- **THEN** 四份都不载入，各有原因；同一个包里写对的照常载入

#### Scenario: 父进度不存在

- **WHEN** `t:b` 的 `parent` 是不存在的 `t:nosuch`，执行 `advancement grant @s through t:b`
- **THEN** 只完成 `t:b` 一个

### Requirement: 进度的条件

玩家做了触发器说的事，并且条件都对得上时，SHALL 达成那一条；`requirements` 的每一组都有一条达成时进度完成。达成过的 SHALL 不再触发，收回以后重新算。

#### Scenario: 几组要求

- **WHEN** 三条条件，`requirements` 是 `[["a","b"],["c"]]`；先达成 `b`，再达成 `c`
- **THEN** 达成 `c` 时完成，`a` 一直没有达成

#### Scenario: 收回以后再来

- **WHEN** 条件是 `tick`、奖励函数里执行 `advancement revoke @s only t:a` 并给一个计分加 1，过 5 刻
- **THEN** 计分是 5

### Requirement: 起作用的触发器

引擎有对应动作的触发器 SHALL 起作用：每刻和位置；物品栏、药水效果变了；学会配方、合成；点方块、放方块、走进方块；吃、用着物品、装桶、耐久变了；和生物互相打伤、打死，摸生物，繁殖，驯服；打开战利品箱、上床、骑上、摔落。别的 SHALL 只认写法，不触发。

#### Scenario: 用物品点方块

- **WHEN** 进度的条件是 `item_used_on_block`，`location` 里要求方块是去皮橡木原木、工具是铁斧；玩家拿铁斧点泥土，再拿铁斧点橡木原木
- **THEN** 点泥土时什么也没发生，不达成；点橡木原木时去了皮，按 `item_used_on_block` 和 `any_block_use` 写的都达成

#### Scenario: 放方块

- **WHEN** 条件是 `placed_block`，`location` 要求方块是石头；玩家放下泥土，再放下石头
- **THEN** 放下石头时才达成

#### Scenario: 物品栏

- **WHEN** 条件是 `inventory_changed`，`items` 是一个钻石；玩家先得到泥土，再得到钻石
- **THEN** 得到钻石的下一刻才达成

#### Scenario: 物品栏里要有几样

- **WHEN** `items` 写了钻石和木棍两项；玩家先有木棍，再得到钻石
- **THEN** 两样都在身上时才达成

#### Scenario: 打死生物

- **WHEN** 条件是 `player_killed_entity`，`entity` 要求是猪；玩家打死一头牛，再打死一头猪
- **THEN** 打死猪时才达成

#### Scenario: 吃东西

- **WHEN** 条件是 `consume_item`，物品是苹果；玩家吃完一个苹果
- **THEN** 达成；吃到一半停下不达成

#### Scenario: 走进方块

- **WHEN** 条件是 `enter_block`，方块是水；玩家站进水里
- **THEN** 达成

#### Scenario: 引擎没有的事

- **WHEN** 条件是 `villager_trade`
- **THEN** 照常载入，不会自己达成，`advancement grant` 能给

### Requirement: 完成时

进度完成时 SHALL 照原版的次序给奖励：战利品表里的物品放进物品栏、放不下的掉在脚下，学会配方，以玩家的身份跑函数（2 级权限、不回话）。有 `display` 且没有关掉 `announce_to_chat` 的，规则 `show_advancement_messages` 开着时 SHALL 在聊天栏说；没有关掉 `show_toast` 的 SHALL 在屏幕右上角弹出提示。

#### Scenario: 奖励

- **WHEN** 奖励里有战利品表（3 个钻石）、配方 `minecraft:stick` 和函数，完成它
- **THEN** 身上多 3 个钻石，学会了这个配方，函数里的 `@s` 是玩家

#### Scenario: 只给一次

- **WHEN** 完成以后再 `advancement grant` 同一个
- **THEN** 命令失败，奖励没有再给

#### Scenario: 聊天栏

- **WHEN** 完成一个 `frame` 是 `challenge` 的进度；关掉规则再完成另一个
- **THEN** 前一个在聊天栏说 `chat.type.advancement.challenge`，带玩家和进度的名字；后一个不说

#### Scenario: 右上角的提示

- **WHEN** 完成一个有图标和标题的进度
- **THEN** 右上角滑出一条，有图标、`frame` 对应的一行字和标题，5 秒后收回

### Requirement: 进度的存档

玩家的进度 SHALL 随存档，记下每条是什么时候达成的。重载数据包以后 SHALL 照新的文件接着算；文件没有了的进度不算完成，文件回来以后还在。

#### Scenario: 存和读

- **WHEN** 达成两条条件里的一条，存档再读
- **THEN** 那一条还是达成的；再达成另一条就完成，不会重新给已经给过的奖励

#### Scenario: 重载

- **WHEN** 完成 `t:a`，把文件里的条件多加一条再 `reload`
- **THEN** `t:a` 变成没完成，原来那条还算达成

### Requirement: advancement 命令

`advancement grant|revoke <玩家> only <进度> [<条件>]`、`from`、`until`、`through <进度>`、`everything` SHALL 照原版：2 级权限；`from` 是它和子孙，`until` 是它和祖先，`through` 是两者。反馈、失败的说法和返回值照原版。

#### Scenario: 给和收

- **WHEN** 执行 `advancement grant @s only t:a`，再 `advancement revoke @s only t:a`
- **THEN** 反馈依次是 `commands.advancement.grant.one.to.one.success` 和 `commands.advancement.revoke.one.to.one.success`

#### Scenario: 一条条件

- **WHEN** `t:a` 有条件 `x`、`y`，执行 `advancement grant @s only t:a x`，再执行一次，再执行 `… only t:a z`
- **THEN** 第一次成功，`t:a` 没有完成；第二次报 `commands.advancement.grant.criterion.to.one.failure`；第三次报 `commands.advancement.criterionNotFound`

#### Scenario: 一条线

- **WHEN** 树是 `a → b → c` 和 `b → d`，执行 `advancement grant @s until t:b`、`advancement grant @s through t:b`
- **THEN** 前一条给 `b`、`a`；后一条再给 `c`、`d`，返回 2（给成了几个）

#### Scenario: 没有可做的

- **WHEN** 都没有进展时执行 `advancement revoke @s everything`；执行 `advancement grant @s only t:nosuch`
- **THEN** 前一条报 `commands.advancement.revoke.many.to.one.failure`，后一条报 `advancement.advancementNotFound`

### Requirement: 按进度选玩家

选择器的 `advancements={<进度>=<true|false>}`、`advancements={<进度>={<条件>=<true|false>}}` 和玩家谓词的 `advancements` SHALL 照玩家的进度判断。选择器里没有这个进度时 SHALL 选不到。

#### Scenario: 选择器

- **WHEN** 完成了 `t:a`、没完成 `t:b`，执行 `execute if entity @a[advancements={t:a=true,t:b=false}]`、`execute if entity @a[advancements={t:b=true}]`、`execute if entity @a[advancements={t:nosuch=false}]`
- **THEN** 只有第一条成立

#### Scenario: 选择器里的条件

- **WHEN** `t:a` 的条件 `x` 达成、`y` 没有，执行 `execute if entity @a[advancements={t:a={x=true,y=false}}]`
- **THEN** 成立

#### Scenario: 谓词

- **WHEN** 谓词是 `entity_properties`，玩家部分写 `advancements: {"t:a": true}`
- **THEN** 完成 `t:a` 以后才成立

### Requirement: 经验奖励

进度的 `rewards.experience` SHALL 在完成时照 `AdvancementRewards.grant` 给玩家这么多点经验。

#### Scenario: 给经验

- **WHEN** 进度 `t:a` 的奖励是 `{"experience":20}`，执行 `advancement grant @s only t:a`，再执行一次
- **THEN** 玩家多了 20 点经验（2 级），第二次不再给
