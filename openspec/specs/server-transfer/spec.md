# server-transfer Specification

## Purpose

规定专用服务器怎么把玩家转到另一个服务器：客户端照服务器说的地址换过去，说明自己是转来的；服务器用 `accepts-transfers` 决定收不收，不收的给出原因；连不上时回到菜单、说清楚。

## Requirements

### Requirement: 照服务器说的换过去

在服务器的世界里收到 `transfer` 包时，客户端 SHALL 离开这个世界，用同一个身份连到包里的主机和端口，显示连接页；连上以后和平常一样进世界。连不上时 SHALL 显示断开页和原因。

#### Scenario: 换到另一个服务器

- **WHEN** 甲在服务器一里，服务器一执行 `transfer <服务器二的主机> <端口> 甲`，服务器二写着 `accepts-transfers=true`
- **THEN** 服务器一里没有甲了，甲进了服务器二

#### Scenario: 那边连不上

- **WHEN** `transfer` 给的端口没有服务器在听
- **THEN** 甲离开了服务器一，看到断开页，写着连不上的原因

#### Scenario: 刚进去就被转走

- **WHEN** 甲刚登录服务器一、世界还没开起来，服务器一就发 `transfer`，接着断开
- **THEN** 甲照样去连服务器二，不停在断开页

### Requirement: 收不收转来的人

`accepts-transfers=false` 时专用服务器 SHALL 不让转过来的客户端进，断开原因是 `multiplayer.disconnect.transfers_disabled`；直接连来的不受影响。

#### Scenario: 不收

- **WHEN** 服务器二没有改 `accepts-transfers`，甲被转过去
- **THEN** 甲进不去，断开的原因是 `multiplayer.disconnect.transfers_disabled`；乙直接连服务器二进得去
