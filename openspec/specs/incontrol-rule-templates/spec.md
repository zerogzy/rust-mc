# incontrol-rule-templates Specification

## Purpose

让规则模板随 InControl 模组管理，按指定版本生成可用的程序目录，允许开发者取回旧版程序复现问题，同时确保本地规则不进入包也不会被模板覆盖。

## Requirements

### Requirement: 模板位置与取包

取包工具 MUST 读取指定提交中的模板并放到目标 rules 目录，不得覆盖已有目录。

#### Scenario: 当前模板

- **WHEN** 检查仓库跟踪的模板并从只有 mods/incontrol/rules 的提交取包，工作区另有未提交规则
- **THEN** 仓库根 rules 无跟踪文件，模组目录和包内 rules 均恰有 spawn、loot、breakevents、placeevents、leftclicks、rightclicks、effects 七个 json，每个字节为两个方括号和换行 LF，未提交规则不进入包

#### Scenario: 旧提交

- **WHEN** 当前工作区采用新布局，取一个只有根 rules 的旧提交
- **THEN** 包内 rules 的文件名和内容与旧提交逐字节相同

#### Scenario: 已有规则

- **WHEN** 目标 rules 目录已有用户自定义 spawn.json
- **THEN** 提取失败，原文件逐字节不变，目录中没有新增文件
