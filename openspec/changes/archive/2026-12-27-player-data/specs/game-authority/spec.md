## MODIFIED Requirements

### Requirement: 存档不变
系统 SHALL 读得进以前的存档，读进来再存，每一项的值不变。玩家自己的东西 SHALL 挪到他的文件里，别的 SHALL 留在 `world.json` 原来的字段。

#### Scenario: 旧存档
- **WHEN** 读一份改之前存下的世界，不推进就再存一次
- **THEN** `world.json` 除了玩家、重生点、末影箱、说过的提示以外的每个字段都和原来相同；那几项在房主的文件里，值和原来相同
