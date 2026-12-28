## REMOVED Requirements

### Requirement: 只有权威一侧知道的反馈
**Reason**: 里面说的电脑的声音跟着电脑搬进了模组，走模组自己的消息。
**Migration**: 前两个场景在「服务端说给本人的反馈」，「电脑的声音」见 `cc-system-devices` 的「声音」。

## ADDED Requirements

### Requirement: 服务端说给本人的反馈
服务端不和本人共用一个世界时，快捷栏上方的提示（包括手里的东西说的话）和自己的工具用坏的声音 SHALL 由服务端发给本人。

#### Scenario: 快捷栏上方的提示
- **WHEN** 服务端那边设了重生点、模组也说了一句，再关掉规则 `tnt_explodes`、拿打火石右键 TNT
- **THEN** 客户端收到"已设置重生点"、模组的那句和"这里不能点 TNT"

#### Scenario: 铲子用坏了
- **WHEN** 生存模式的玩家用只剩一点耐久的木铲挖掉一格土
- **THEN** 他收到 `entity.item.break`
