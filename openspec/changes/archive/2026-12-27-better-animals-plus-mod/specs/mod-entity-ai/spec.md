## MODIFIED Requirements

### Requirement: Goal 选择器

模组类型的生物 SHALL 由行为选择器驱动，语义照 26.3 `GoalSelector`：优先级数字小的先；两条 Goal 占同一个标志（移动、看、跳、目标）时，只有优先级数字更小、而且对方可以打断时才换下对方；每条 Goal 按 `canUse` → `start` → `tick`…… → `canContinueToUse` 为假 → `stop` 走。节拍照 `Mob.serverAiStep`：每 2 刻完整走一次，标了每刻更新的 Goal 每刻 `tick`。引擎原有的种类和登记了 `Wild` 的类型不走这里，行为 SHALL 不受它影响。

#### Scenario: 优先级高的换下低的

- **WHEN** 测试生物有两条自己写的 Goal 都占移动标志：优先级 5 的 `canUse` 总是真，优先级 2 的在第 10 刻起 `canUse` 为真；世界走 20 刻
- **THEN** 优先级 5 的先 `start`，之后被 `stop` 一次，优先级 2 的 `start` 一次；记录里 `stop` 在后一个 `start` 之前

#### Scenario: 低的换不下高的

- **WHEN** 优先级 2 的 Goal 占着移动标志一直在跑，优先级 5 的同标志 Goal `canUse` 总是真；世界走 20 刻
- **THEN** 优先级 5 的一次也没有 `start`

#### Scenario: 不能打断的不被换下

- **WHEN** 优先级 5 的 Goal 声明不能打断、正在跑，优先级 2 的同标志 Goal `canUse` 总是真；世界走 20 刻
- **THEN** 优先级 5 的没有被 `stop`，优先级 2 的一次也没有 `start`

#### Scenario: 标志不同的同时跑

- **WHEN** 一条占移动标志、一条占看标志的 Goal，`canUse` 都总是真；世界走 10 刻
- **THEN** 两条都 `start` 了一次，都没有 `stop`

#### Scenario: 不能继续就停

- **WHEN** 一条 Goal 的 `canUse` 只在第一次是真，`canContinueToUse` 在 `tick` 了 3 次以后为假；世界走 30 刻
- **THEN** 它恰好 `start` 1 次、`tick` 3 次、`stop` 1 次

#### Scenario: 每刻更新的和隔刻更新的

- **WHEN** 两条标志不同、一直在跑的 Goal，一条标了每刻更新，一条没标；世界走 40 刻
- **THEN** 标了的 `tick` 39～40 次，没标的 `tick` 20～21 次

#### Scenario: 禁用标志

- **WHEN** 一条占移动标志的 Goal 正在跑，另一条 Goal 在 `tick` 里把移动标志禁用；世界再走 4 刻
- **THEN** 占移动标志的那条被 `stop`，之后不再 `start`

#### Scenario: 原有生物不受影响

- **WHEN** 同一个种子、没有装模组的世界里放牛、狼、鸡各一只，走 400 刻，和本变更之前记下的位置、朝向、血量对照
- **THEN** 三只的位置、朝向、血量和记下的完全一样

