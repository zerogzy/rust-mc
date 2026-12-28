## REMOVED Requirements

### Requirement: 即时命中的枪同样倒回

**Reason**: 枪搬进模组 `pointblank`。
**Migration**: 枪的场景见能力 `pointblank` 的「枪由服务端结算」；打玩家的见「不倒回的」；给模组用的见「模组也能倒回」。

## ADDED Requirements

### Requirement: 模组也能倒回

模组在服务端自己算命中时 SHALL 能问某只生物在玩家说的画面时刻的碰撞箱，能倒回多远和原版攻击一样由引擎定；没说时刻的 SHALL 得不到，按现在的算。

#### Scenario: 没说时刻

- **WHEN** 模组问一只生物在第 0 刻（没说）的碰撞箱
- **THEN** 没有，模组按现在的算

### Requirement: 不倒回的

会飞的弹射物和打玩家 SHALL NOT 倒回。

#### Scenario: 打玩家不倒回

- **WHEN** 攻击另一名玩家，说的时刻他够得着，现在够不着
- **THEN** 没打中
