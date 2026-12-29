# better-days Specification

## Purpose

模组「更好的日子」的玩法：睡觉时时间加速而不是直接跳到早上，醒来有提示，白天和夜晚各自的快慢写在它的配置里。默认不装，不装时照原版。

## Requirements

### Requirement: 睡觉时时间飞快地过
装着更好的日子时，够的人睡着以后时间 SHALL 每刻走 110，走到早上就停在早上，人醒来，天气重置，快捷栏上方显示 “Tempus fugit!”。睡着时天气 SHALL 跟着快。

#### Scenario: 睡到早上
- **WHEN** 时刻 15000 躺下，正下着雨
- **THEN** 不到 100 刻就到 24000，人醒来，雨停，显示 “Tempus fugit!”

#### Scenario: 睡觉的比例凑不够
- **WHEN** 规则 `players_sleeping_percentage` 是 101，躺 200 刻
- **THEN** 时间照平时走，人不醒，没有提示

### Requirement: 白天夜晚各自的快慢
配置文件 `betterdays-common.toml` 的 `daySpeed`、`nightSpeed` SHALL 决定白天、夜里时间走多快，默认都是 1；12500 到 23500 算夜里。

#### Scenario: 夜里慢一半
- **WHEN** `nightSpeed` 是 0.5，从 12490 走 20 刻
- **THEN** 前 10 刻每刻走 1，后 10 刻每刻走 0.5

### Requirement: 床上的钟
装着更好的日子时，躺在床上的界面 SHALL 画一个 64 像素大的钟，离屏幕右上角的两条边各 16 像素。位置、大小、边距写在 `betterdays-client.toml` 的 `clockAlignment`、`clockScale`、`clockMargin`。`betterdays-common.toml` 的 `displayBedClock` 或 `enableSleepFeature` 关掉时不画。没装这个模组时 MUST NOT 画。

#### Scenario: 躺着时
- **WHEN** 装着更好的日子，画床上的界面
- **THEN** 画了一个钟

#### Scenario: 别的界面和关掉以后
- **WHEN** 画聊天的界面；或者 `displayBedClock`、`enableSleepFeature` 有一项是 false，画床上的界面
- **THEN** 没有钟
