## ADDED Requirements

### Requirement: 锁住的地图

锁住的地图 SHALL NOT 再画（照 `MapItem.inventoryTick`），图上的旗帜标记不再检查；带着它的玩家和展示框的标记照常。锁没锁 SHALL 随存档，并写在 `ClientboundMapItemData.locked` 里。没有这一项的旧存档 SHALL 当没锁。提示框里锁住的地图 SHALL 多一行灰色的 `filled_map.locked`（照 `MapId.addToTooltip`）。

#### Scenario: 锁住以后不画

- **WHEN** 拿着锁住的地图站 20 刻，期间旁边一格草换成水
- **THEN** 图的每个像素都没有变，客户端收到的包里 `locked` 是真，玩家的标记照样跟着走

#### Scenario: 原来那张照画

- **WHEN** 从一张图锁出一张新的，再拿着原来那张站 20 刻，旁边一格草换成水
- **THEN** 原来那张变了，锁住的没有变

#### Scenario: 存盘再开

- **WHEN** 世界里有一张锁住的、一张没锁的地图，存盘再打开；再打开一个没有这一项的旧存档
- **THEN** 两张锁没锁和存之前一样；旧存档里的都没锁

#### Scenario: 提示框

- **WHEN** 看一张锁住的地图、一张没锁的地图、制图台结果格里要锁住的那张的提示框
- **THEN** 第一张和第三张有 `filled_map.locked` 这一行，第二张没有；第三张没有编号那一行
