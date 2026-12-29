# vanilla-extra-variants Specification

## Purpose

原版扩展模组里僵尸、骷髅、蜘蛛的五个变种：尸壳、流浪者、沼骸、焦骸、洞穴蜘蛛，照 26.3 的行为、药效、转化、生成条件和样子来；连同引擎为它们补的转化、带药效的箭、剪毛和沉底的规则。

## Requirements

### Requirement: 尸壳

装着 `vanilla_extra` 时 SHALL 有 `minecraft:husk`，行为照 26.3 `Husk`：和僵尸一样追人，太阳晒不着火；空着手打中的 SHALL 加饥饿，时长是 140 刻乘区域难度的整数部分。

#### Scenario: 打中让人饿

- **WHEN** 普通难度，区域难度是 2，空手的尸壳打中玩家
- **THEN** 玩家有 280 刻的饥饿

#### Scenario: 不怕太阳

- **WHEN** 正午，尸壳在露天站 600 刻
- **THEN** 一直没着火

#### Scenario: 泡在水里变僵尸

- **WHEN** 尸壳的头泡在水里 901 刻
- **THEN** 过了 600 刻开始发抖，901 刻时原地变成僵尸，手里和身上的东西还在，放 `entity.husk.converted_to_zombie`

### Requirement: 沉在水里

僵尸、骷髅两类（含变种）SHALL 照 26.3 在水里沉到底，不往上浮；苦力怕、蜘蛛照旧往上浮。

#### Scenario: 四格深的水

- **WHEN** 僵尸、骷髅、苦力怕各放在四格深的水里 200 刻
- **THEN** 僵尸、骷髅站在水底，苦力怕的头露出水面

#### Scenario: 走得上岸

- **WHEN** 僵尸在一格深的水池底，玩家在岸上
- **THEN** 僵尸游上岸，打到玩家

### Requirement: 带药效的箭

流浪者、沼骸、焦骸的箭 SHALL 分别带 600 刻缓慢、100 刻中毒、600 刻虚弱，伤到了才加。沼骸、焦骸 SHALL 每 70 刻射一箭，困难难度 50 刻；流浪者和骷髅一样 40 刻、20 刻。焦骸自己 SHALL 不受虚弱影响。

#### Scenario: 各带各的

- **WHEN** 三种各射中玩家一次
- **THEN** 玩家分别有缓慢、中毒、虚弱

#### Scenario: 没伤到不加

- **WHEN** 流浪者的箭打中刚挨过打、还在无敌时间里的玩家
- **THEN** 玩家没有缓慢

#### Scenario: 焦骸不怕虚弱

- **WHEN** 给焦骸、流浪者各加虚弱
- **THEN** 流浪者有，焦骸没有

### Requirement: 骷髅变流浪者

骷髅陷在细雪里 140 刻 SHALL 开始发抖，一直不出来的第 301 刻 SHALL 原地变成流浪者；中途出来的 SHALL 从头算。

#### Scenario: 冻够了

- **WHEN** 骷髅在细雪里 441 刻
- **THEN** 原地是一只流浪者，手里还拿着弓

#### Scenario: 中途出来

- **WHEN** 骷髅在细雪里 100 刻，出来，再进去 100 刻
- **THEN** 没有发抖，还是骷髅

#### Scenario: 冻到一半存档

- **WHEN** 发抖的骷髅存档再读回
- **THEN** 剩下的刻数不变

### Requirement: 剪沼骸

玩家拿剪刀右键沼骸 SHALL 剪下蘑菇（照战利品表 `shearing/bogged` 掉两个），剪刀掉 1 点耐久；剪过的 SHALL 不能再剪，随存档。

#### Scenario: 剪一次

- **WHEN** 拿剪刀右键沼骸两次
- **THEN** 第一次掉两个蘑菇，头上的蘑菇没了；第二次什么也不发生

### Requirement: 洞穴蜘蛛

装着 `vanilla_extra` 时 SHALL 有 `minecraft:cave_spider`，12 点血；打中 SHALL 加中毒，普通难度 140 刻，困难 300 刻，简单没有。

#### Scenario: 毒随难度

- **WHEN** 简单、普通、困难难度下各打中玩家一次
- **THEN** 中毒分别是没有、140 刻、300 刻

### Requirement: 自然生成

尸壳、流浪者、焦骸 SHALL 只在看得见天的暗处生成，流浪者头上的细雪不算挡着。群系的名单 SHALL 认得尸壳、流浪者、沼骸、焦骸、洞穴蜘蛛。

#### Scenario: 要看得见天

- **WHEN** 夜里，头上有屋顶和没有屋顶的两处暗地
- **THEN** 尸壳、流浪者、焦骸只能在没有屋顶的那处生成，沼骸两处都能

#### Scenario: 细雪里

- **WHEN** 夜里，露天的地上盖着一层细雪
- **THEN** 流浪者能在细雪里生成，骷髅、沼骸不能

#### Scenario: 名单认得它们

- **WHEN** 装着 `vanilla_extra` 读 26.3 的群系
- **THEN** 引擎不认识的种类是 37 种，沙漠的名单里尸壳是认得的

### Requirement: 外观和掉落

五种 SHALL 用官方 jar 里的贴图画出来，SHALL 照官方 jar 的战利品表掉东西。

#### Scenario: 画得出来

- **WHEN** 装着 `vanilla_extra`，客户端读官方 jar
- **THEN** 五种的模型、贴图都建得出来，剪过的沼骸没有蘑菇那几面

#### Scenario: 掉落

- **WHEN** 五种各被玩家打死 300 只
- **THEN** 尸壳掉腐肉，流浪者、沼骸、焦骸掉箭和骨头，洞穴蜘蛛掉线和蜘蛛眼
