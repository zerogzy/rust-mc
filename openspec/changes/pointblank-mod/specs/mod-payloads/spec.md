## ADDED Requirements

### Requirement: 收到就处理的消息

照 NeoForge `PayloadRegistrar.executesOn(HandlerThread.NETWORK)`，模组 SHALL 能把一种消息登记成收到就处理，不等下一个世界刻；处理时 SHALL 能读写世界、物品栏和生物，处理里发出的声音和消息 SHALL 当场送出去。没这么登记的 MUST NOT 改变。

#### Scenario: 两刻之间

- **WHEN** 单人游戏两刻之间发一条这样的消息，处理时挖掉一格、回一条消息
- **THEN** 不走下一刻，那一格就没了，回的消息也到了

## REMOVED Requirements

### Requirement: 枪的动作走消息

**Reason**: 枪搬进模组 `pointblank`。
**Migration**: 见能力 `pointblank` 的「联机时开枪」，三个场景原样搬过去。
