## MODIFIED Requirements

### Requirement: 测试时只装一部分模组

客户端 SHALL 接受命令行参数 `--mods <id,id,…>`，只装列表里这些 id 的模组（顺序仍按游戏的模组列表）；给了列表里没有的 id SHALL 启动失败，报错里含有那个 id。不给这个参数时装默认的模组：从底层搬出来的和 Carry On（`modlist::OPTIONAL`）SHALL 默认不装，写进 `--mods` 才装，其余的都装。这个参数用于装默认不装的模组，也用于跑分和测试，对照"不装某个模组"时的数字。

#### Scenario: 只装 InControl

- **WHEN** 客户端带 `--mods incontrol` 启动
- **THEN** 注册表里查不到 `mcwwindows:oak_window`，事件总线里有 InControl 的处理器

#### Scenario: 不认识的 id

- **WHEN** 客户端带 `--mods incontrol,nothing_here` 启动
- **THEN** 启动失败，报错信息里含有 `nothing_here`

#### Scenario: 从底层搬出来的默认不装

- **WHEN** 不带 `--mods` 启动，再带 `--mods passablefoliage` 启动
- **THEN** 前一次没装 `passablefoliage`，也没装 `carryon`，后一次只装了它
