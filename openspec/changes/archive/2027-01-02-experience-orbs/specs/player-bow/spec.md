# Spec Delta

## MODIFIED Requirements

### Requirement: 玩家的箭

玩家射的箭 SHALL 照 `AbstractArrow.onHitEntity` 打生物和别的玩家：伤害是速度乘 2 向上取整，暴击箭再加 0 到一半加 1；打中算玩家打的。刚射出来还没离开玩家身边时 SHALL 打不到自己，离开以后落回来 SHALL 打得到。

#### Scenario: 打中僵尸

- **WHEN** 玩家对着 5 格外的僵尸拉满射一箭
- **THEN** 僵尸掉血、往后退，把玩家当成目标

#### Scenario: 射死了掉东西

- **WHEN** 玩家用箭射死一只生物
- **THEN** 只有玩家打死才掉的东西照掉，也掉经验球

#### Scenario: 朝天上射

- **WHEN** 玩家笔直朝上射一箭，站着不动
- **THEN** 箭落下来时能打到自己
