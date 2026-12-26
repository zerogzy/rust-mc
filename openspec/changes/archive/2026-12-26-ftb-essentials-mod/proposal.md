## Why

用户 2026-12-26 09:30 定：FTB 指令搬出底层，做成 `mods/` 下的模组，照 jar 的行为和每条的权限等级，走模组接口注册命令，底层只剩原版命令。现在 26 条指令写死在 `crates/game/src/essentials.rs`，抢在原版命令前面、不看权限，数据是 `Game` 的字段。

## What Changes

- 新模组 `ftbessentials`（`mods/ftbessentials/`），照 FTB Essentials 2101.1.10。默认不装（用户 10:40 定），`--mods` 里写上才装。
- 名字照 jar：`/anvil`、`/crafting`、`/stonecutter` 改成 `/open anvil|crafting|stonecutter`；`/kit` 补全 13 个子命令；加 `/give_me_kit`。权限照 jar：0 级的人人能用，2 级的要允许作弊。
- 底层去掉写死的指令和它的优先次序、`Game::ess`、存档的 `ess` 一项、`/help` 里的特例。**BREAKING**：旧存档里的家、路径点、套件不再读。
- 模组接口加：玩家登录事件；带颜色的文字；指令读物品栏、出生点、地面；传送、开原版菜单、改血量饥饿飞行无敌速度、改物品栏格子的命令；模组自带的语言文字。

## Capabilities

### New Capabilities

- `ftb-essentials`：FTB Essentials 模组的指令。
- `mod-server-commands`：模组指令要用的服务端接口。

### Modified Capabilities

- `commands-chat`、`mod-commands`、`game-authority`：去掉写死的指令。
- `commands-core`：「允许作弊」「聊天栏执行原版命令」里关于写死的指令的话去掉。

## Impact

- `crates/sim/src/hooks`、`crates/modapi`、`crates/game`、`crates/client`、`crates/modlist`、`mods/ftbessentials`。
- 引擎没有对应系统的指令写进 `debt.md`。
