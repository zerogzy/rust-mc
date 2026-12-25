## MODIFIED Requirements

### Requirement: 聊天栏接入

聊天栏里以 `/` 开头的一行，第一个词是模组注册的指令时 SHALL 交给它执行，反馈按行显示：成功白色，失败红色；解析错误显示两行红字：错误说明，和出错位置之前最多 10 个字加剩下的字加"此处"标记。引擎自带的指令（FTB Essentials 的）和模组的重名时，玩家有权限用自带的就用自带的，没有权限就当自带的那条不存在。`/help` SHALL 一行列一条有权限的指令，模组的在最后。输入框的补全 SHALL 含有模组指令。玩家死着时除了 `/help` SHALL NOT 执行。

#### Scenario: 执行和反馈

- **WHEN** 测试模组注册 `/rmctest ping`，反馈成功文字 `pong`；玩家在聊天栏发 `/rmctest ping`
- **THEN** 聊天栏多一行白色的 `pong`

#### Scenario: 出错时的两行

- **WHEN** 玩家发 `/rmctest add x 3`
- **THEN** 聊天栏多两行红字，第一行是 `parsing.int.expected` 的文字，第二行是 `...ctest add x 3` 后面接 `command.context.here` 的文字

#### Scenario: 写死的指令优先

- **WHEN** 测试模组也注册了 `/heal`，允许作弊的世界里受了伤的玩家发 `/heal`
- **THEN** 玩家血满了，模组的执行函数没有调

#### Scenario: 都不认识的指令

- **WHEN** 玩家发 `/nosuchcommand`
- **THEN** 聊天栏显示 `command.unknown.command` 的文字，和没有模组指令时一样

#### Scenario: help 里有

- **WHEN** 玩家发 `/help`
- **THEN** 显示的文字里有 `/heal`，后面有 `/rmctest`

#### Scenario: 输入框补全

- **WHEN** 玩家打开聊天栏输入 `/rmct`，按 Tab
- **THEN** 输入框变成 `/rmctest`；接着输入空格和 `pi` 再按 Tab，变成 `/rmctest ping`

#### Scenario: 死着时不执行

- **WHEN** 玩家死着，发 `/rmctest ping`
- **THEN** 执行函数没有调
