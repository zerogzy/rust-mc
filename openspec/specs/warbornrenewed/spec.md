# warbornrenewed Specification

## Purpose

装上 WarBorn Renewed 时多出来的头盔、防弹衣、护腿、夜视仪、望远镜和电子战背包：数值、穿法、开关、看到的效果。默认不装，要和饰品栏一起装。

## Requirements

### Requirement: 装上才有

WarBorn SHALL 是模组 `warbornrenewed`，默认不装；装它 SHALL 同时要有 `curios`。不装时 MUST 没有它的物品、配方、按键和屏幕效果。

#### Scenario: 默认不装

- **WHEN** 不加参数启动
- **THEN** 物品表里没有 `6b47_emr`、`binocular`，按键设置里没有夜视仪那一项

### Requirement: 护甲

每件护甲 SHALL 只能穿进自己那一格，数值照原模组的材料表；盔甲格里的 SHALL 减伤，饰品格里的 MUST NOT 减伤。爆炸伤害 SHALL 再乘防爆倍率。换上、脱下 SHALL 出原模组的声音，刚进世界的 20 刻里不出。

#### Scenario: 穿上减伤

- **WHEN** 头上右键换上一顶凯夫拉头盔
- **THEN** 护甲值是 2，韧性 0.5，手里换成原来头上的东西

#### Scenario: 饰品格不减伤

- **WHEN** 吉利服上衣放在饰品格里
- **THEN** 护甲值是 0，身上画得出来

#### Scenario: 防爆

- **WHEN** 穿着一件防爆 0.02 的头盔挨 10 点爆炸伤害
- **THEN** 减完护甲以后再少 2%

### Requirement: 夜视仪

头上戴着带夜视仪的头盔时，按夜视仪键 SHALL 把它放下或翻起，模型 SHALL 播对应的动画，放下时屏幕 SHALL 换成那种夜视仪的效果。头上不是夜视仪时按键 MUST 什么都不做。

#### Scenario: 放下再翻起

- **WHEN** 戴着四目夜视仪按一次夜视仪键，再按一次
- **THEN** 第一次屏幕效果变成第 1 种，第二次没有效果；两次各响一声

### Requirement: 望远镜

拿着望远镜按住右键 SHALL 举起来：视野缩到十分之一，走路变慢，屏幕四周变暗；松开或换了东西 SHALL 放下。

#### Scenario: 举起和放下

- **WHEN** 拿着望远镜按住右键 20 刻后松开
- **THEN** 按着时视野是原来的十分之一，松开后马上恢复

### Requirement: 电子战背包

电子战背包 SHALL 能放进饰品栏的背部格，按它的键 SHALL 开关，提示文字 SHALL 说开着还是关着。

#### Scenario: 开关

- **WHEN** 背着电子战背包按一次开关键
- **THEN** 背上那件变成开着，提示文字跟着变
