# parcool Specification

## Purpose

跑酷模组（`mods/parcool`，默认不装）：装上以后玩家能做的跑酷动作、体力怎么花怎么回、土狼时间。不装时玩家的移动和按键照原版，见 `player-extension`。

## Requirements

### Requirement: 跑酷动作

装了跑酷以后，玩家 SHALL 能做 ParCool 的动作（疾跑、躲闪、受身、猫挂、撑越、蹬墙跳、滑墙、跑墙、挂杠、趴下、滑铲、俯冲等），触发的条件、数值和先后 MUST 照 ParCool 3.4.3.3。默认键位 MUST 照原件。

#### Scenario: 往左躲闪

- **WHEN** 体力满的玩家朝南站着，按住左和躲闪
- **THEN** 下一刻往东挪了超过 0.3 格，体力少 80

#### Scenario: 疾跑更快

- **WHEN** 按着前进、疾跑和跑酷的疾跑键跑 40 刻
- **THEN** 比只按原版疾跑快 20% 以上

### Requirement: 体力

动作 SHALL 消耗体力，站在地上 SHALL 慢慢恢复；体力用光后 MUST 变慢、不能疾跑，直到回满。体力条 SHALL 显示在饥饿条上面，体力 40 刻没变时不画。

#### Scenario: 恢复

- **WHEN** 玩家在平地上站 150 刻
- **THEN** 体力是满的 2000

### Requirement: 土狼时间

不是起跳离开地面的，3 刻以内 SHALL 还算站在地上（ParCool `EntityMixin.onOnGround`）。没装跑酷时 MUST 照原版，离地就不算。

#### Scenario: 浅水里走跳

- **WHEN** 在一格深的浅水里依次站、走、走着跳、潜行、疾跑、往左跳，一共 90 刻
- **THEN** 装了跑酷时每一刻的位置和速度都和搬成模组之前一样；没装时照原版，最后往左跳那 8 刻跳得低一些
