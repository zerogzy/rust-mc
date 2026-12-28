## ADDED Requirements

### Requirement: 菜单界面里打字

模组的菜单界面 SHALL 能说自己的输入框正在哪里打字；打字时按下的字母 SHALL NOT 当成快捷键（关界面、换格子），按 Ctrl+V 时 SHALL 拿得到剪贴板里的字，输入法正在拼的字 SHALL 交给它。

#### Scenario: 名字里有 E

- **WHEN** 在邮筒的附言里打一个 e
- **THEN** 界面还开着，附言里多了一个 e
