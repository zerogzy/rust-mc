# net-computers Specification

## Purpose

规定联机时家具的电脑、CC 电脑和口袋电脑怎么打开、怎么用：电脑在服务端那边跑，玩家的键盘、鼠标和开关发过去，屏幕发回来；只有开着它的人能操作。

## Requirements

### Requirement: 家具的电脑

联机时右键家具的电脑，服务端 SHALL 让他打开电脑界面。智能家居里开关和这台电脑在同一张网里的电器，SHALL 由服务端办；不在这张网里的 SHALL 不办。

#### Scenario: 开一台电器

- **WHEN** 甲打开电脑，在智能家居里打开接在网里的电灯开关
- **THEN** 服务端的开关开了，甲、乙都看得到

#### Scenario: 不在网里的

- **WHEN** 甲开着电脑，发来开关另一台没接进来的电器
- **THEN** 那台电器没变

### Requirement: CC 电脑

联机时右键 CC 电脑、使用口袋电脑，服务端 SHALL 开机并让他打开终端，屏幕 SHALL 跟着服务端那台走。键盘、鼠标、粘贴、开关机和重启 SHALL 发给服务端那台。只有他开着的那台 SHALL 收他的输入。

#### Scenario: 打一行命令

- **WHEN** 甲打开 CC 电脑，敲 `type rom` 和回车
- **THEN** 甲的屏幕上出现 `directory`

#### Scenario: 两个人看着同一台

- **WHEN** 甲、乙都开着同一台电脑，甲敲字
- **THEN** 乙的屏幕上也出现甲敲的字

#### Scenario: 口袋电脑

- **WHEN** 甲使用手上的口袋电脑，敲 `type rom` 和回车，再关掉界面
- **THEN** 甲的屏幕上出现 `directory`，关掉以后手上那台的屏幕还是最后的样子

#### Scenario: 不是他开着的

- **WHEN** 乙没有打开电脑，发来给甲那台电脑的关机
- **THEN** 甲的电脑还开着
