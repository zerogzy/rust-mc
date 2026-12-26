# mod-server-commands Specification

## Purpose

模组指令要读世界、改玩家时用的接口：登录事件、带颜色的文字、服务端的只读视图、改玩家的命令、模组自带的语言文字。

## Requirements

### Requirement: 玩家登录事件

照 NeoForge `PlayerEvent.PlayerLoggedInEvent`：打开世界后玩家走第一刻时 SHALL 触发一次 `PlayerLoggedIn`，处理器交出的命令当场执行。重生 SHALL NOT 触发。

#### Scenario: 打开世界
- **WHEN** 测试模组订阅事件，打开世界，走 5 刻
- **THEN** 触发了 1 次

#### Scenario: 重生
- **WHEN** 接着玩家死亡、重生，走 5 刻
- **THEN** 还是 1 次

### Requirement: 带颜色的反馈

反馈的文字 SHALL 能带 `ChatFormatting` 的颜色，聊天栏按它画；没带颜色时成功是白的、失败是红的。

#### Scenario: 金色的一行
- **WHEN** 指令用 `send_success` 给金色的文字
- **THEN** 聊天栏那一行是金色

#### Scenario: 没有颜色
- **WHEN** 指令给没有颜色的成功文字
- **THEN** 那一行是白的

### Requirement: 指令读服务端

指令的执行函数 SHALL 能读到玩家的 36 格物品栏、世界出生点和朝向、玩家的重生点、视距，以及任意一列的地面高度和群系，那一列不需要加载过。

#### Scenario: 读物品栏
- **WHEN** 物品栏第 20 格有 7 个石头，测试指令读第 20 格
- **THEN** 得到 7 个石头

#### Scenario: 读没加载的地面
- **WHEN** 测试指令读 10000 格外那一列
- **THEN** 得到地面高度，那里的区块没有因此加载

### Requirement: 改玩家的命令

模组 SHALL 能交这些玩家命令：传送、打开原版菜单、设血量、吃、灭火、清掉全部效果、改能不能飞和无敌、改移动速度、设物品栏的一格。指令里交的 SHALL 在这条指令返回之前生效。

#### Scenario: 传送
- **WHEN** 测试指令交 `Teleport` 到 (100.5, 80, 0.5)、朝向 (90, 0)
- **THEN** 指令返回时玩家在那里，速度是 0

#### Scenario: 打开菜单
- **WHEN** 测试指令交 `OpenMenu` 工作台
- **THEN** 权威一侧开着工作台菜单，并通知界面打开

#### Scenario: 换掉同一个修饰符
- **WHEN** 用同一个 id 先后交速度加 50%、加 100%
- **THEN** 走路是原来的两倍，不是三倍

#### Scenario: 编号超出
- **WHEN** 交 `SetInventorySlot`，编号是 99
- **THEN** 什么都不变，不崩

### Requirement: 模组自带的文字

模组 SHALL 能注册某个语言的翻译表。当前语言没有的键 SHALL 用 `en_us` 的，`run\mods` 里模组 jar 的同名键 SHALL 盖过它。

#### Scenario: 中文
- **WHEN** 模组注册了 `zh_cn` 和 `en_us` 两张表，游戏语言是 `zh_cn`
- **THEN** 查那个键得到中文

#### Scenario: 没有这种语言
- **WHEN** 游戏语言是 `ja_jp`
- **THEN** 得到 `en_us` 的文字

#### Scenario: 表写坏了
- **WHEN** 注册的表不是合法的 json
- **THEN** 启动失败，报错里有模组的 id 和语言代码
