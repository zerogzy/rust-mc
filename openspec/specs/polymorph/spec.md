# polymorph Specification

## Purpose

同一种摆法能合出好几样东西时，结果格上面出一个按钮，点开以后挑要哪一样（照模组 Polymorph）。默认不装，不装时和原版一样，直接出排在第一的那一样。

## Requirements

### Requirement: 一种摆法挑一样结果

装了多态合成时，合成格的摆法能合出两样以上，结果格上方 SHALL 有一个按钮；点它 SHALL 展开一排选项，每样一格，点中哪样结果格 MUST 变成哪样并收起。点别处 SHALL 收起，而且按下的这一下 MUST NOT 点到下面的格子。只有一样时 MUST NOT 有按钮。

#### Scenario: 挑第二样

- **WHEN** 摆法能合出两样，点按钮，再点第二个选项
- **THEN** 结果格变成第二样，选项收起

#### Scenario: 点别处收起

- **WHEN** 选项展开着，点一个有东西的格子
- **THEN** 选项收起，手上没有拿起东西

#### Scenario: 只有一样

- **WHEN** 摆法只能合出一样
- **THEN** 没有按钮

### Requirement: 没装时照原版

没装多态合成时，结果格 MUST 是第一样，界面上 MUST NOT 有这个按钮。

#### Scenario: 没有按钮

- **WHEN** 没装模组，摆法能合出两样，点原来按钮在的位置
- **THEN** 结果格还是第一样
