## REMOVED Requirements

### Requirement: 命令由权威一侧执行
**Reason**: 写死的指令没有了，两个场景改用模组指令。
**Migration**: 见「指令由权威一侧执行」。

## ADDED Requirements

### Requirement: 指令由权威一侧执行
聊天栏里 `/` 开头的一行 SHALL 交给权威一侧执行，先找模组指令，再找原版命令；要显示的行从返回值里取，要开的界面由权威一侧通知。函数文件的每刻 SHALL 在 `Game::tick` 里跑。玩家死着时 SHALL 照常执行，同原版。

#### Scenario: 原版命令
- **WHEN** 允许作弊的世界里，只有 `Game`，执行 `/time set 1000`
- **THEN** 世界时间是 1000，返回一行白字

#### Scenario: 不认识的命令
- **WHEN** 执行 `/nosuchcommand`
- **THEN** 返回两行红字，世界不变

#### Scenario: 模组指令传送玩家
- **WHEN** 测试模组的指令交传送命令，执行它
- **THEN** 返回时玩家在那个位置

#### Scenario: 要开界面的指令
- **WHEN** 测试模组的指令交打开工作台菜单的命令，执行它
- **THEN** 权威一侧开了一个随身的工作台容器，并通知界面打开

#### Scenario: 死着时发命令
- **WHEN** 允许作弊的世界里玩家死着，执行 `/time set 1000`
- **THEN** 世界时间是 1000，返回一行白字

