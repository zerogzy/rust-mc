## MODIFIED Requirements

### Requirement: 命令由权威一侧执行
聊天栏里 `/` 开头的一行 SHALL 交给权威一侧执行，写死的指令、模组指令、原版命令的先后不变；要显示的行从返回值里取，要开的界面由权威一侧通知。函数文件的每刻 SHALL 在 `Game::tick` 里跑。玩家死着时 SHALL 照常执行，同原版。

#### Scenario: 原版命令
- **WHEN** 允许作弊的世界里，只有 `Game`，执行 `/time set 1000`
- **THEN** 世界时间是 1000，返回一行白字

#### Scenario: 不认识的命令
- **WHEN** 执行 `/nosuchcommand`
- **THEN** 返回两行红字，世界不变

#### Scenario: 写死的传送
- **WHEN** 执行 `/sethome`，走开，再执行 `/home`
- **THEN** 玩家回到设家的位置

#### Scenario: 要开界面的指令
- **WHEN** 执行 `/crafting`
- **THEN** 权威一侧开了一个随身的工作台容器，并通知界面打开

#### Scenario: 死着时发命令
- **WHEN** 允许作弊的世界里玩家死着，执行 `/time set 1000`
- **THEN** 世界时间是 1000，返回一行白字
