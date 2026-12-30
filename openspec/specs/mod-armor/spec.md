# mod-armor Specification

## Purpose

模组怎么把一件物品登记成护甲：穿在哪一格、减多少伤、穿脱的声音，换护甲时收到的事件，以及穿在人和盔甲架身上时由模组自己画出来的样子。

## Requirements

### Requirement: 物品能登记成护甲

模组 SHALL 能在物品属性里写穿哪个盔甲格、护甲值、韧性、击退抗性和穿上的声音。这种物品 SHALL 只能放进那一格，右键 SHALL 和身上那件交换，盔甲格里的数值 SHALL 加起来减伤。它默认的 `minecraft:equippable` 组件 SHALL 写着同一格，命令照它放。

#### Scenario: 右键换上

- **WHEN** 拿着护甲值 5 的胸甲右键，身上穿着另一件胸甲
- **THEN** 胸甲格换成手里那件，原来那件到手里，护甲值是 5

#### Scenario: 放错格子

- **WHEN** 把胸甲往头盔格放
- **THEN** 放不进去

#### Scenario: 用命令穿上

- **WHEN** 对自己执行 `item replace entity @s armor.chest with <模组的胸甲>`，再对 `armor.legs` 执行一次
- **THEN** 胸甲格里是那件胸甲；护腿格放不进去

### Requirement: 换护甲的事件

盔甲格里换成另一种物品时引擎 SHALL 触发一次事件，带哪一格、原来的和现在的；东西没换时 MUST NOT 触发。

#### Scenario: 换上脱下各一次

- **WHEN** 穿上头盔，过几刻再脱下
- **THEN** 触发两次，格子都是头

### Requirement: 模组画穿着的东西

模组 SHALL 能登记一层，在人和盔甲架身上画穿着的东西，拿得到六个部件的姿势、四个盔甲格和露在外面的额外格子。别的玩家身上 SHALL 也画。

#### Scenario: 人和盔甲架

- **WHEN** 人和盔甲架都穿着测试模组的头盔
- **THEN** 登记的层各调一次，能分出哪个是盔甲架
