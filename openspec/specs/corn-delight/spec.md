# corn-delight Specification

## Purpose

装上玉米乐事时多出来的两截高的玉米、它能做的菜和给厨锅、砧板补的配方；默认不装，要和农夫乐事一起装，不装时没有这些方块和物品。

## Requirements

### Requirement: 玉米乐事是可选的模组

玉米乐事的方块、物品和配方 SHALL 由模组 `corn_delight` 提供，要装 `farmersdelight` 才能装，默认不装；不装时引擎 MUST NOT 有它们。

#### Scenario: 默认不装

- **WHEN** 按默认的模组列表启动
- **THEN** 没有 `corn_delight` 的方块和物品

#### Scenario: 装上

- **WHEN** 带着 `farmersdelight` 和 `corn_delight` 启动
- **THEN** 表里的方块和物品都认得，它给厨锅和砧板的配方也在

### Requirement: 两截高的玉米

玉米长到 4 龄 SHALL 往上冒出上半截；下半截没了，上半截 SHALL 站不住。骨粉 SHALL 先催下半截，长满了接着催上半截。

#### Scenario: 催出上半截

- **WHEN** 对长满的下半截用骨粉
- **THEN** 上面一格长出上半截，它站得住

#### Scenario: 下半截没了

- **WHEN** 下半截没了
- **THEN** 上半截站不住
