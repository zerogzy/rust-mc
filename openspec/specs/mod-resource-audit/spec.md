# mod-resource-audit Specification

## Purpose

让开发者只使用当前客户端内置的扁平叠加包即可审查资源，也能按指定顺序叠加尚未接入的包，从报告查到资源最终来自哪个包以及被覆盖的来源。

## Requirements

### Requirement: 审查叠加资源

审查器 MUST 按 assets 的内置顺序和用户显式追加顺序读取资源，报告给出覆盖前后来源。

#### Scenario: 只装内置包

- **WHEN** AUDIT_DATA 中只有 tech.bin 和无关的损坏 map.bin，tech.bin 有语法错误的物品定义，原版 jar 中同一物品定义有效
- **THEN** 退出码为 0，静态检查.txt 在物品定义解析失败处列出该物品与科技模组，不要求 food.bin

#### Scenario: 依次追加同名包

- **WHEN** AUDIT_TECH 指向替代包，AUDIT_DATA 目录为空，AUDIT_EXTRA 指向不同目录的两个 demo.bin，三个包的同一方块定义内容依次不同且最后一份语法错误
- **THEN** 退出码为 0，报告列出科技模组→demo 和 demo→demo#2 两次覆盖，方块解析失败来源为 demo#2

#### Scenario: 缺少显式输入

- **WHEN** 内置包可读，AUDIT_EXTRA 指向不存在的 absent.bin
- **THEN** 退出码非零，错误包含 absent.bin
