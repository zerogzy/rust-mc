## MODIFIED Requirements

### Requirement: 掉落照打死它的那个玩家算

玩家打死的动物，看手里东西的掉落和生物掉落事件的 `near` SHALL 照动手的那个玩家算。

#### Scenario: 拿刀的是另一个人

- **WHEN** 甲空手、乙拿着厨刀，乙打死一头牛；另一次由甲打死
- **THEN** 乙打死的多掉生牛杂，甲打死的不多掉；事件里的 `near` 分别是乙和甲的位置
