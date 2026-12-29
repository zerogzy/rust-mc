# vanilla-extra-zombie-villager Specification

## Purpose

原版扩展模组里的僵尸村民：照 26.3 按群系穿衣服、随机抽职业，和僵尸一样打人，连同模型、衣服和职业的贴图层、掉落和生成来。治好变回村民等引擎有了村民再做。

## Requirements

### Requirement: 僵尸村民

装着 `vanilla_extra` 时 SHALL 有 `minecraft:zombie_villager`，照 26.3 `ZombieVillager`：大小、属性、打人、叫增援、穿盔甲和僵尸一样，声音是自己的，泡在水里不变成溺尸。

#### Scenario: 和僵尸一样打人

- **WHEN** 夜里离玩家 6 格
- **THEN** 它走过来打玩家，一下 3 点；它有 20 血、2 点护甲

#### Scenario: 掉落

- **WHEN** 玩家打死很多只
- **THEN** 掉腐肉，偶尔掉铁锭、胡萝卜、土豆，不掉别的

### Requirement: 衣服和职业

自然生成的僵尸村民 SHALL 穿脚下那个群系的衣服（7 种，别的群系是平原的）；职业 SHALL 从 15 种里随便抽。衣服、职业、等级 SHALL 存盘，并照 26.3 `VillagerProfessionLayer` 一层层画出来。

#### Scenario: 照群系穿

- **WHEN** 在每一种列出来的群系里自然生成一只；在森林里生成一只；在沙漠里不走生成放一只
- **THEN** 穿的是对应的衣服；森林的、不走生成的是平原的

#### Scenario: 职业随便抽、存了再读

- **WHEN** 放 300 只；把其中一个农民存盘再读
- **THEN** 15 种职业都有；读回来的衣服、职业、等级不变

#### Scenario: 用命令摆出来

- **WHEN** `/summon` 时写明沙漠、农民、3 级；再用 `/data merge` 只改职业；另召唤一只只写雪原的
- **THEN** 头一只先是沙漠、农民、3 级，改完只有职业变了；另一只穿雪原的衣服、没有职业、1 级

#### Scenario: 样子

- **WHEN** 用官方 jar 画没职业的、农民、傻子、小的
- **THEN** 贴图都读得到，成体高 34.5 像素、小的 16.3 像素；分别画 2、4、3、2 层
