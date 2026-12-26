# open-to-lan Specification

## Purpose

单人世界对局域网开放：在世界选项页或用 `publish`、`unpublish` 命令打开和关闭第二个监听，来客的名额、命令权限和强制游戏模式，以及在局域网里广播自己、让别人的服务器列表找得到。

## Requirements

### Requirement: 开放和关闭

单人世界 SHALL 能对局域网开放和关闭。开放以后别的客户端 SHALL 能照端口连上并走完登录，连房主最多 8 人；关闭时 SHALL 用「服务器已关闭」断开来客，本地玩家不受影响。

#### Scenario: 开放后能连
- **WHEN** 单人世界开放，另一个客户端照给出的端口连
- **THEN** 连上，两个玩家都在服务端的名单里

#### Scenario: 关闭
- **WHEN** 有来客时关闭
- **THEN** 来客看到「服务器已关闭」，本地玩家还在名单里，这个端口连不上了

#### Scenario: 退出世界
- **WHEN** 开放着的时候退出世界
- **THEN** 来客断开，端口放掉，广播停下

#### Scenario: 冒用房主的名字
- **WHEN** 来客的名字和房主一样
- **THEN** 登录被拒绝，房主不受影响

#### Scenario: 人满了
- **WHEN** 房主加来客已经有 8 人，又来一个
- **THEN** 新来的被拒绝，原因是服务器已满

### Requirement: 世界选项页的多人游戏一节

世界选项页 SHALL 照原版 26.3 有局域网开关、端口、来客的命令权限、强制来客用默认模式四项，点「应用更改」才生效，结果写在聊天栏。端口 SHALL 在 1024 到 65535 之间，空着时由系统分配。

#### Scenario: 打开开关
- **WHEN** 打开局域网开关，端口空着，点「应用更改」
- **THEN** 世界开放，聊天栏写出端口

#### Scenario: 端口不能用
- **WHEN** 端口填 80、填字母，或者填一个已经被占用的
- **THEN** 端口框变红并说明原因，「应用更改」点不动

#### Scenario: 换端口
- **WHEN** 已经开放，改了端口再应用
- **THEN** 旧端口关掉，新端口能连

#### Scenario: 跟着变灰
- **WHEN** 局域网开关关着，或者不允许命令
- **THEN** 来客的命令权限是关的、点不动，提示写明是哪一种原因

### Requirement: publish 和 unpublish 命令

`publish [allowCommands] [port]` 和 `unpublish` SHALL 照原版 26.3：要 4 级权限，`publish` 返回端口，`unpublish` 返回 1。

#### Scenario: 开放
- **WHEN** 执行 `publish true`
- **THEN** 世界开放，来客的命令权限打开，返回端口，聊天栏写出端口

#### Scenario: 已经开放
- **WHEN** 再执行一次 `publish`
- **THEN** 报错，写出现在的端口，原来的开放不受影响

#### Scenario: 端口被占用
- **WHEN** `publish false <被占用的端口>`
- **THEN** 报「无法开放」，世界没有开放

#### Scenario: 关闭
- **WHEN** 开放着执行 `unpublish`，再执行一次
- **THEN** 第一次关闭成功，第二次报没有开放

### Requirement: 局域网广播

开放期间 SHALL 每 1.5 秒往局域网发一次说明和端口，格式和原版兼容，另带本项目的版本。

#### Scenario: 认得出来
- **WHEN** 解析自己发的广播、原版的广播、缺结尾标记的广播、说明里带标记的广播
- **THEN** 第一种得到说明和端口，其余的不列出来

#### Scenario: 自己的说明里带标记
- **WHEN** 世界的名字里有 `[/MOTD]`
- **THEN** 发出去的广播仍然能解析出正确的端口
