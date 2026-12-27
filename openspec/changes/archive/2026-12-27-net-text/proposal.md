# net-text：文字由客户端翻译，带样式

## 为什么

`demo\联机剩下的.md` 第 9、10 条。命令引擎有四十多处先用服务端的语言表把字翻译好，再当成原文发出去：服务端和客户端语言不同时，玩家看到的是服务端的语言（专用服务器没有官方语言文件时，看到的是语言键）。协议的 `Component` 只有颜色，没有斜体、粗体；`tellraw` 里几段不同颜色的字，到聊天栏只剩第一种。

## 改什么

- 命令说给玩家的话（`say`、`me`、`msg`、`teammsg`、`tellraw`、`title`、进度公告、反馈里的实体名、物品名、效果名、难度、模式……）都带语言键发出去，由客户端翻译。
- 记分项、队伍、血条的名字，进度提示的标题，存的是文字组件，不是翻译好的字。
- 文字带样式：颜色、粗体、斜体、下划线、删除线、随机字，从 `tellraw` 一直到画在屏幕上，几段各是各的。
- 快捷栏上方的提示（床被占了、模组的提示）发给联机的玩家，现在完全没有发。

## 不做

- 点击、悬停、插入（`click_event`、`hover_event`、`insertion`）：聊天栏现在点不了，另开变更。
- 自己起的名字（命名牌、铁砧）照旧只存字；`CustomName` 里写了语言键的，显示时翻译。
- 随机字（`obfuscated`）只传，不画动画。

## 影响

- 规格：新增 `net-text`；`net-commands` 的「反馈走系统消息」不变。
- 代码：`protocol/src/component.rs`、`sim/src/hooks/command.rs`、`sim/src/commands/`、`game/src/{command,mod_host,cmd}.rs`、`server/src/chat.rs`、`client/src/component.rs`、`client/src/gui/`。
- 协议版本加一。记分板存档里名字的写法变了，旧的照样能读。
