## MODIFIED Requirements

### Requirement: 其余界面经过渡动作
还没有逐个设计包的老界面（家具和机器的按钮、告示牌、投影仪）SHALL 经一个通用的界面动作交给权威一侧，设计文档里列明每种以后换成什么。

#### Scenario: 机器的按钮
- **WHEN** 工作站选好配方、材料够，发"做一份"的动作
- **THEN** 材料扣掉，成品在手上

#### Scenario: 告示牌
- **WHEN** 发写好四行字的动作
- **THEN** 那块告示牌上是这四行字

## REMOVED Requirements

### Requirement: 枪由权威一侧结算

**Reason**: 枪搬进模组 `pointblank`。
**Migration**: 见能力 `pointblank` 的「枪由服务端结算」，五个场景原样搬过去。

### Requirement: 界面不能整格改背包

**Reason**: 三个场景里有两个是改枪和打印机的，枪搬进模组 `pointblank`。
**Migration**: 要求不变，见「界面只发动作」；两个枪的场景见能力 `pointblank` 的「改枪和武器打印机」。

## ADDED Requirements

### Requirement: 界面只发动作

本地 SHALL NOT 直接指定背包某一格变成什么；每种操作有自己的动作，由 `Game` 检查。

#### Scenario: 没有整格覆盖的动作

- **WHEN** 搜 `game` 和 `client` 的源码
- **THEN** 没有 `UiAct::Slots`，也没有 `Port::slots`
