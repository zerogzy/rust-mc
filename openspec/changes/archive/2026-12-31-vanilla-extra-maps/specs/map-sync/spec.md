## ADDED Requirements

### Requirement: 物品带来的标记

带着地图的人手里那叠、挂在展示框里的那叠有组件 `minecraft:map_decorations` 时，服务端 SHALL 把里面的标记一起发给看得到这张图的人，种类用 26.3 `map_decoration_type` 注册表的编号。图上记着「不限距离」的，标记在图外时 SHALL 画在边上，320 以外的玩家 SHALL 是 `player_off_limits`；没记的 SHALL 照旧不画。「不限距离」SHALL 随存档，没有这一项的旧存档 SHALL 当没有。

#### Scenario: 目标在图里

- **WHEN** 拿着一张目标在图里的探险地图
- **THEN** 标记的种类和位置照 26.3 算，转角是 8

#### Scenario: 目标在图外

- **WHEN** 目标在图外，图是不限距离的；再换成一张没记这一项的
- **THEN** 前一张的标记在朝着目标的那条边上，后一张没有这个标记

#### Scenario: 人走得很远

- **WHEN** 拿着不限距离的图走到离中心超过 320 个像素的地方
- **THEN** 边上是 `player_off_limits`

#### Scenario: 展示框里

- **WHEN** 把探险地图挂进展示框，旁边的人没带这张图
- **THEN** 框里画着目标的标记，不画玩家的

#### Scenario: 存盘再开

- **WHEN** 存盘再打开
- **THEN** 图还是不限距离的，物品上的目标标记还在
