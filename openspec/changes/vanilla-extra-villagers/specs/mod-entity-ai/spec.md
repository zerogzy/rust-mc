# mod-entity-ai Specification

## ADDED Requirements

### Requirement: 会开门的寻路

实体类 SHALL 能登记"会开门"和"要找多远"（照 `PathNavigation.setCanOpenDoors`、`setRequiredPathLength`）。会开门的把标签 `#minecraft:mob_interactable_doors` 里、手能开的门当成走得过去，走到时打开，走过去以后关上；有同种的正要从这扇门过时 SHALL NOT 关（照 `InteractWithDoor`）。没登记的生物寻路 SHALL 不变。

#### Scenario: 穿过关着的木门

- **WHEN** 会开门的测试生物和目标之间是一堵墙，墙上有一扇关着的橡木门
- **THEN** 它走到了目标，路上门开过，走到以后门是关着的

#### Scenario: 铁门过不去

- **WHEN** 同样的墙，门是关着的铁门
- **THEN** 它没有走到目标，门一直关着

#### Scenario: 不会开门的

- **WHEN** 同样的墙和橡木门，换成没登记会开门的测试生物
- **THEN** 它没有走到目标，门一直关着

#### Scenario: 后面还有同伴

- **WHEN** 两只会开门的同种生物一前一后穿过同一扇门
- **THEN** 两只都走到了目标，后一只过门的时候门没有关上过

#### Scenario: 找得够远

- **WHEN** 登记了要找 48 格远的生物，目标在绕过一堵长墙、路长 45 格的地方
- **THEN** 找到的路到得了目标

### Requirement: 有 Brain 的生物哪里走得

登记了 `Brain` 的生物找路 SHALL 照原版的 `WalkNodeEvaluator`、`PathType`：不在铁轨上的不走上铁轨；火和着火的方块上走得过去，代价 16；水里、水边、火和仙人掌旁边代价 8；身子占几格高按现在的碰撞箱算。别的生物寻路 SHALL 不变。

#### Scenario: 不走上铁轨

- **WHEN** 屋子唯一的出口地上铺着铁轨，会开门的测试生物要去外面
- **THEN** 找到的路到不了目标；同样的出口没有铁轨时到得了

#### Scenario: 绕开仙人掌

- **WHEN** 平地上一株仙人掌长在直路中间
- **THEN** 找到的路到得了目标，不经过紧挨着仙人掌的八格

#### Scenario: 小的钻矮洞

- **WHEN** 屋子唯一的出口只有 1 格高
- **THEN** 幼体找到的路到得了外面的目标，成体的到不了
