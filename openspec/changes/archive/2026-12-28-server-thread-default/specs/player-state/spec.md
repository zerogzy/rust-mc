## ADDED Requirements

### Requirement: 睡觉由服务端说
躺在哪张床上 SHALL 随本人的身体状态一起发，没变不发。客户端 SHALL 照它躺下、起来，屏幕变黑按自己数的刻数。点起床 SHALL 发 `ServerboundPlayerCommand` 的 `StopSleeping`，服务端办了才起来。

#### Scenario: 躺下，点起床
- **WHEN** 服务端让玩家夜里躺在床上，几刻以后他点了起床
- **THEN** 客户端先躺下、屏幕变黑，点了以后等服务端说了才起来，两边站在同一个地方

### Requirement: 烟花的推力
推着本人的烟花有几枚 SHALL 随本人的身体状态一起发，客户端预测滑翔时 SHALL 按这个数算推力。

#### Scenario: 两枚
- **WHEN** 服务端那边两枚烟花连在玩家身上，然后烧完
- **THEN** 客户端先按 2 枚算，再按 0 枚算
