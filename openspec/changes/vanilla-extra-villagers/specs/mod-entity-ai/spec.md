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
