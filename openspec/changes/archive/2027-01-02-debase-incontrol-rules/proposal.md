# InControl 规则模板随模组维护

## Why

仓库根目录的七个空规则文件只供 InControl 使用。模组已能在首次启动时生成这些文件，取包工具仍依赖仓库根目录的副本。

## What Changes

- 模板原样移到 mods/incontrol/rules。根 rules/ 留给本地配置，忽略其内容。
- 取包时按指定提交的布局提取模板，保留 exe 旁的 rules/ 和旧提交取包能力。
- Horizon 833aa39ae 没有本项目的 InControl 打包约定，未涉及原版行为，无适用代码可移植。

## Capabilities

### New Capabilities

- `incontrol-rule-templates` — 规则模板归属与跨版本取包。

### Modified Capabilities

无。保留 game-directory 和 incontrol-rules 的全部场景。

## Impact

涉及模板、忽略规则、说明、取包和测试。客户端和专服仍读原有位置。已修改的根规则在切换版本前应另存备份，切换后可原样放回。无协议、存档或启用策略改动。
