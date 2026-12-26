# 提案：passable-foliage-mod

## Why

用户 2026-12-26 定：底层里不是原版 26.3 的东西现在就搬进 `mods/`。人、生物、掉落物能穿过树叶是模组「叶间穿行」（Passable Foliage，`passablefoliage`）的玩法，却写死在 `crates/world`、`crates/sim` 里；原版的树叶是实心的，能站人。它改了原版行为，所以第一个搬。

## What Changes

- 底层的树叶改回原版：挡住身子、弹丸，能站人，生物寻路绕开。
- 新模组 `passablefoliage`（`mods/passablefoliage/`）：树叶没有碰撞；在树叶里走得慢、沙沙响、摔进去被托住。在 `modlist` 里，默认不装（用户 2026-12-26 定：搬出来的模组默认不装，一打开就是原版），`--mods` 里写上它才装，装上和搬之前一样。
- 模组列表分出"默认不装"的一份（`modlist::OPTIONAL`），以后搬出来的模组都加进去。`real_earth` 是用户点名的，也放进去：不给 `--mods` 时新建世界的地图类型只有普通和超平坦，真实地球的老世界照旧提示要装模组。
- 模组接口加一个最小的口子：按方块标签去掉实体碰撞，并登记"实体在这个方块里"的回调（照原版 `BlockBehaviour.entityInside`）。
- 出生点不再特殊处理树叶，照原版只看碰撞箱：没装模组时玩家落在树冠顶上，装了模组时落在树下的地面上。

## Capabilities

### New Capabilities

- `entity-inside`：模组按标签去掉方块的实体碰撞，并登记实体在方块里时的回调。
- `passable-foliage`：叶间穿行模组的行为。

### Modified Capabilities

- `vanilla-terrain`：「玩家在世界出生点附近落地」加一个场景：头顶是树叶时照原版站在树冠上。原来测试里的"落在树下的地面上"没有写成规格场景，搬进 `passable-foliage`。没有 REMOVED 的需求。
- `mod-loading`：「测试时只装一部分模组」里不给 `--mods` 时装的是默认的那些，不再是全部，加一个场景。
- `earth-mod`：「真实地球是模组」从在默认的名单里改成默认不装，加一个场景。

## Impact

- `crates/world/src/blocks.rs`、`crates/sim`（`collide.rs`、`player.rs`、`mob/mod.rs`、`hooks/`，新文件 `entity_inside.rs`）、`crates/modapi`、`crates/game/src/spawn.rs`、`crates/modlist`。
- 旧存档照样打开。
- 不做：原件的附魔「叶上行走」、配置文件、`headHitter`（以前就没做），记在 `debt.md`。
