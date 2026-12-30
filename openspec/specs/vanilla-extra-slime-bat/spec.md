# vanilla-extra-slime-bat Specification

## Purpose

原版扩展模组里的史莱姆和蝙蝠：照 26.3 的大小、蹦着走、裂开、碰着伤人、倒挂和惊飞、生成条件、掉落和样子来；连同引擎为它们开的自己写移动、改大小、消失时做事的接口。

## Requirements

### Requirement: 史莱姆的大小

装着 `vanilla_extra` 时 SHALL 有 `minecraft:slime`，照 26.3 `AbstractCubeMob`、`Slime`：大小 n 从 1 到 127，生成时是 1、2、4；宽高是 0.52 × n，血是 n²，速度是 0.2 + 0.1n，攻击是 n。大小 SHALL 存盘（`Size` 是 n − 1）。

#### Scenario: 三种大小

- **WHEN** 照自然生成放 200 只
- **THEN** 只有 1、2、4 三种，都有；大小 4 的宽 2.08 格、16 血、攻击 4，大小 1 的宽 0.52 格、1 血

#### Scenario: 存了再读

- **WHEN** 大小 4、剩 7 血的存盘再读回来
- **THEN** 还是大小 4、7 血，宽 2.08 格

### Requirement: 史莱姆跳着走

史莱姆 SHALL 一跳一跳地走：落地后隔 10 到 29 刻跳一次，有目标时隔的时间是三分之一。落地 SHALL 压扁、溅黏液球的碎屑；和别的生物一样会摔伤（26.3 里摔不伤的是岩浆怪）。

#### Scenario: 追人

- **WHEN** 大小 2 的史莱姆离玩家 10 格
- **THEN** 它跳着过来，等下一跳的时候站着不动，打到玩家

#### Scenario: 摔下来

- **WHEN** 大小 4 的从 10 格高掉下来
- **THEN** 掉 7 点血，有落地的声音

### Requirement: 史莱姆碰着就打

大小大于 1 的史莱姆 SHALL 每刻打碰着它、看得见的玩家，伤害是它的攻击，伤到了放 `entity.slime.attack`；大小 1 的、没有 AI（`NoAI`）的 SHALL 不打人。

#### Scenario: 大的小的

- **WHEN** 普通难度，大小 4 和大小 1 的各贴着玩家站 40 刻
- **THEN** 大小 4 的打掉 4 点血，大小 1 的一点不打

#### Scenario: 没有 AI 的

- **WHEN** 大小 4、带 `NoAI` 的贴着玩家 40 刻
- **THEN** 一点不打

### Requirement: 裂开

大小大于 1 的史莱姆死透时 SHALL 裂成 2 到 4 只大小减半的，血是满的，带着原来的药水效果。

#### Scenario: 打死大的

- **WHEN** 打死 60 只大小 4 的
- **THEN** 每只裂出 2 到 4 只大小 2、4 血的，三种只数都有

#### Scenario: 打死小的

- **WHEN** 打死大小 1 的
- **THEN** 不裂

#### Scenario: 掉落

- **WHEN** 各打死 300 只
- **THEN** 大小 1 的掉 0 到 2 个黏液球，大小 2 的什么都不掉

### Requirement: 史莱姆在哪生成

史莱姆 SHALL 只在两种地方生成：`allows_surface_slime_spawns` 的群系里 y 在 51 到 69 之间、亮度不高的地方，机会看月相（满月 0.5，新月 0）；史莱姆区块里 y 小于 40 的地方，十次里一次。史莱姆区块 SHALL 照原版按世界种子算。

#### Scenario: 史莱姆区块

- **WHEN** 种子 1，算 (0, 0) 起 100 × 100 个区块
- **THEN** 和 `java.util.Random` 照 `WorldgenRandom.seedSlimeChunk` 算出来的一样

#### Scenario: 沼泽和月相

- **WHEN** 沼泽 y 64 的夜里
- **THEN** 满月时刷得出来，新月时刷不出来；平原两样都刷不出来

### Requirement: 蝙蝠

装着 `vanilla_extra` 时 SHALL 有 `minecraft:bat`，照 26.3 `Bat`：6 血，倒挂在实心方块下面，4 格以内来人、头上的方块没了、挨打都会飞起来；飞着时往 30 刻左右换一次的地方飞，头上是实心方块时百分之一的机会挂回去。摔不伤，别的生物推不动它。

#### Scenario: 来人就飞

- **WHEN** 蝙蝠挂着，玩家在 10 格外，再走到 3 格
- **THEN** 10 格外 100 刻不动，贴着上面的方块；走近以后飞起来

#### Scenario: 拆掉方块

- **WHEN** 拆掉它挂着的方块
- **THEN** 下一刻飞起来，放 `entity.bat.takeoff`

#### Scenario: 飞着

- **WHEN** 在空旷处飞 200 刻
- **THEN** 一直在动，不落地停住，每刻走不到 1 格

#### Scenario: 在哪生成

- **WHEN** 石头上、地面高度以下、全黑
- **THEN** 刷得出来；地面上、草方块上刷不出来

### Requirement: 样子

史莱姆 SHALL 画里外两层，外层半透明，跟着大小和压扁变形；蝙蝠 SHALL 照原版的关键帧动画，挂着时倒过来、合着翅膀，飞着时扇。

#### Scenario: 史莱姆两层

- **WHEN** 画一只大小 4 的
- **THEN** 里层是模型，外层是半透明的一个 8 × 8 × 8 的方块，都放大 4 倍

#### Scenario: 蝙蝠两个姿势

- **WHEN** 分别画挂着的、飞着的
- **THEN** 挂着的身子倒过来不动，飞着的翅膀在动
