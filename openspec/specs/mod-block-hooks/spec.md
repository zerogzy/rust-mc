# mod-block-hooks Specification

## Purpose

模组方块能照 26.3 的名字给出红石信号、捆绑线信号，决定中键拿到什么、方块实体的组件跟不跟着掉落；没有覆盖这些方法的方块照原来的样子。

## Requirements

### Requirement: 模组方块给红石
模组方块 SHALL 能说自己是红石源、每一面给多少弱红石和强红石，还能给捆绑线；变了以后 SHALL 能只叫那一面的邻居重算。

#### Scenario: 给一面红石
- **WHEN** 模组方块只在一面给红石，那一面和别的面都有红石灯
- **THEN** 只有那一面的灯亮

### Requirement: 掉落和中键照方块实体
模组方块 SHALL 能照方块实体说中键拿到什么；方块实体类型标了 `copies_components` 的，掉落的那个方块物品 SHALL 带上同样的组件。

#### Scenario: 带着数据掉落
- **WHEN** 拆掉标了 `copies_components`、方块实体里有数据的方块
- **THEN** 掉下来的物品带着这份数据
