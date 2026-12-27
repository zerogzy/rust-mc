# 精妙背包搬成模组

## Why

精妙背包不是原版的东西，现在写死在引擎里：世界存档有两张专门的表，物品的 `tag` 有一种专门的写法，存档和网络各有一段专门的代码，捡东西、每刻、换工具、开界面、合成都有专门的分支。用户 2026-12-26 定了底层里不是原版的都搬成模组。

## What Changes

- 新模组 `mods/sophisticatedbackpacks`：背包和升级卡的物品、方块、配方、内容、界面、按键、身上画的背包都搬进去，默认不装；玩起来和搬之前一样。
- 模组接口补几个口子：按一叠物品选模型、染色、加画正面展示的东西；掉落物能标成不消失；捡之前能拿走一部分、每刻能看附近的掉落物；合成时产物能接着用原料的内容；自己画格子的界面能认物品栏的按键、拿提示文字、画立体物品、自己画底纹。
- 引擎去掉 `Level::backpacks`、`Level::upgrades`、`TagKind::Backpack`、`Menu::Pack`、`UiAct::Pack` 和只给它用的分支。
- **BREAKING**：旧存档里背包的内容读不出来（开发阶段允许）；联机协议的物品写法少一种，协议版本加一。

## Capabilities

### New Capabilities

- `sophisticatedbackpacks`：精妙背包模组装上以后的样子。
- `mod-item-models`：模组按一叠物品的内容选模型和颜色。

### Modified Capabilities

- `interaction-events`、`mod-screens`、`mod-recipes`：上面那几个口子。
- `game-authority`、`net-id-tables`：去掉精妙背包的部分，场景搬进 `sophisticatedbackpacks`。

## Impact

- `crates/world`（`backpack`、`blocks`、`old`、`visual`）、`crates/sim`（`backpack`、`level`、`rules`、`redstone`、`place`、`uses`）、`crates/game`（`pack_work`、`menu/pack`、`menu/act`、`stored`、`extra`、`drops`、`interact`、`someone`、`state`、`step`）、`crates/server`（`stack`、`sync/item`、`world/save`、`payloads`）、`crates/client`（`backpack`、`blockitem`、`gui/icons`、`options`、`main`、`live`、`curio`）、`crates/assets`、`crates/modapi`、`crates/modlist`。
- 科技的分拣机、布料染色借用了 `sim::backpack` 里的 `origin`、`item_tags`、`dye_color`，这三个是通用的，挪到引擎自己的文件里。
