# mod-loading Specification

## Purpose

规定模组怎么定义、怎么列进游戏、启动时检查什么、按什么顺序初始化，让每个功能模组都用同一种方式接入游戏。

## Requirements

### Requirement: 模组 id 的格式

每个模组 MUST 有一个 id，它就是这个模组的命名空间。id 的写法 SHALL 照原版 `net/minecraft/resources/Identifier.java` 的 `isValidNamespace`：不为空，只能由 `a-z`、`0-9`、`_`、`.`、`-` 组成，而且不能是 `..`。启动时检查不通过 SHALL 报错并停止启动，报错里写明是哪个 id、哪里不对。

#### Scenario: 合法的 id 通过检查

- **WHEN** 模组列表里只有一个 id 为 `incontrol` 的模组
- **THEN** 启动检查通过，事件总线建好

#### Scenario: 含原版不允许的字符

- **WHEN** 模组列表里分别有 id 为 `InControl`、`in control`、`a:b`、`a/b` 的模组（每次一个）
- **THEN** 每次启动检查都失败，报错信息里含有那个 id

#### Scenario: 空 id 和 `..`

- **WHEN** 模组列表里有 id 为空字符串或 `..` 的模组
- **THEN** 启动检查失败

#### Scenario: 原版允许的点和横线

- **WHEN** 模组列表里有 id 为 `my_mod.v2-x` 的模组
- **THEN** 启动检查通过

### Requirement: `minecraft` 留给原版

原版内容是底层框架，不是模组。模组的 id MUST NOT 是 `minecraft`。

#### Scenario: 模组用了 minecraft 作 id

- **WHEN** 模组列表里有 id 为 `minecraft` 的模组
- **THEN** 启动检查失败，报错信息里含有 `minecraft`

### Requirement: 模组 id 不重复

同一份模组列表里，两个模组的 id MUST NOT 相同。

#### Scenario: 两个模组同 id

- **WHEN** 模组列表里有两个 id 都是 `dup` 的模组
- **THEN** 启动检查失败，报错信息里含有 `dup`

### Requirement: 依赖排在前面

模组可以声明依赖哪些模组。被依赖的模组 MUST 在列表里，而且排在依赖它的模组前面。

#### Scenario: 依赖在前

- **WHEN** 列表依次是 `base`、`addon`，`addon` 声明依赖 `base`
- **THEN** 启动检查通过

#### Scenario: 依赖在后

- **WHEN** 列表依次是 `addon`、`base`，`addon` 声明依赖 `base`
- **THEN** 启动检查失败，报错信息里同时含有 `addon` 和 `base`

#### Scenario: 依赖不存在

- **WHEN** 列表里只有 `addon`，`addon` 声明依赖 `base`
- **THEN** 启动检查失败，报错信息里同时含有 `addon` 和 `base`

### Requirement: 按列表顺序各初始化一次

启动时 SHALL 按模组列表的顺序调用每个模组的初始化，每个模组只调用一次；所有模组初始化完以后，事件处理器的集合就固定下来，游戏运行中不再增减。

#### Scenario: 初始化顺序

- **WHEN** 列表依次是 `a`、`b`、`c`，每个模组初始化时把自己的 id 记到同一个记录里
- **THEN** 建好事件总线后，记录依次是 `a`、`b`、`c`，每个 id 只出现一次

#### Scenario: 初始化后处理器不再变化

- **WHEN** 用同一份模组列表建好事件总线，然后触发同一个事件两次
- **THEN** 两次调用到的处理器一样多，顺序也一样

### Requirement: 游戏装载的模组列表

游戏 SHALL 只有一份模组列表，客户端启动时用它建事件总线。本变更里列表 SHALL 含有 `incontrol`，而且这份列表能通过启动检查。

#### Scenario: 列表里有 InControl

- **WHEN** 读取游戏的模组列表
- **THEN** 其中有且只有一个 id 为 `incontrol` 的模组

#### Scenario: 游戏的列表能通过检查

- **WHEN** 用游戏的模组列表建事件总线
- **THEN** 启动检查通过
