## MODIFIED Requirements

### Requirement: 烟花一刻走一步
烟花爆炸的效果 SHALL 每个游戏刻只推进一次，不管模组这一帧发了什么。

#### Scenario: 几颗星的烟花
- **WHEN** 放一个三颗星、不闪烁的烟花，每刻推进
- **THEN** 三颗星在第 0、2、4 刻爆开

## REMOVED Requirements

### Requirement: 开枪当场有反应

**Reason**: 枪搬进模组 `pointblank`。
**Migration**: 见能力 `pointblank` 的「联机时开枪」里的场景「帧里开枪」；引擎的部分见能力 `mod-payloads` 的「收到就处理的消息」。
