## ADDED Requirements

### Requirement: 还写在引擎里的老模组默认不装

还没搬成 `mods/<id>` 的老模组 SHALL 在模组列表里有自己的 id 和依赖，默认不装，写进 `--mods` 才装。没装时，它的方块和物品 MUST NOT 在注册表里，用到它们的配方 MUST NOT 在规则表里，创造模式物品栏 MUST NOT 有它的页，按键设置里 MUST NOT 有它的按键。农夫琐事2 和 Better Animals Plus 不在此列。

#### Scenario: 默认启动

- **WHEN** 用默认的模组列表启动
- **THEN** 注册表里没有这些模组命名空间的方块和物品（农夫琐事2 自带的煎蛋、奶瓶除外），没有空页以外多出来的创造栏页，规则表建得出来，每条配方的产物和原料都在注册表里

#### Scenario: 只装沉浸工程

- **WHEN** 带 `--mods immersiveengineering` 启动
- **THEN** 注册表里有 `immersiveengineering:coke_oven_brick` 之类沉浸工程的方块，没有枪械、家具、通用机械的

#### Scenario: 少写了依赖

- **WHEN** 带 `--mods immersivepetroleum` 启动
- **THEN** 启动失败，报错里有 `immersivepetroleum` 和 `immersiveengineering`

#### Scenario: 按键不响应

- **WHEN** 没装枪械和饰品栏，按默认绑给它们的 R 和 G
- **THEN** 查这两个键绑了哪些动作，都是空的
