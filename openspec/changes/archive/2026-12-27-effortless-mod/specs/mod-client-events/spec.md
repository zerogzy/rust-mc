## ADDED Requirements

### Requirement: 按下攻击键和使用键的事件

在世界里没有开界面时按下攻击键或使用键，SHALL 在引擎处理之前触发 `InteractionKeyMappingTriggered`（照 NeoForge `InputEvent.InteractionKeyMappingTriggered`），带着是哪个键。取消了的这一下，引擎 SHALL NOT 挖、打或使用，直到松开都不算按着。旁观时和手被模组占着时 SHALL NOT 触发。

#### Scenario: 取消攻击

- **WHEN** 处理器取消攻击键的事件，玩家对着石头按住攻击键 20 刻
- **THEN** 石头没有开始挖

#### Scenario: 不取消照常

- **WHEN** 处理器只记下事件、不取消，创造玩家对着石头点一下攻击键
- **THEN** 事件恰好一次，石头挖掉了

### Requirement: 提交自己的几何

每帧画世界时 SHALL 触发 `SubmitCustomGeometry`（照 NeoForge `SubmitCustomGeometryEvent`），处理器能提交方块模型（可以乘上一个颜色）、带颜色的四边形和世界里的字。没有处理器时 SHALL NOT 多做事。

#### Scenario: 半透明的四边形

- **WHEN** 处理器提交一个不透明度一半的四边形和一个不透明的
- **THEN** 前者进半透明那一遍，后者进不透明那一遍，颜色和位置照给的

### Requirement: 每刻事件里读世界

在世界里时，`ClientTickPre`、`ClientTickPost` SHALL 能让处理器读方块、预演放置，并拿到物品栏的一份拷贝；预演 SHALL NOT 改变世界和物品栏。

#### Scenario: 预演不改世界

- **WHEN** 处理器在 `ClientTickPost` 里把一格改成石头
- **THEN** 世界里那一格不变
