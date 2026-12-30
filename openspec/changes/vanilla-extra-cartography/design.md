# 设计

## Context

照的 26.3 源码：`world/inventory/CartographyTableMenu.java`、`client/gui/screens/inventory/CartographyTableScreen.java`、`world/level/block/CartographyTableBlock.java`、`world/item/MapItem.java`（`onCraftedPostProcess`、`inventoryTick`）、`world/level/saveddata/maps/MapItemSavedData.java`（`locked`、`scaled`）。

已经有的：`sim::entity_menu::EntityMenu`（原料格、结果、拿走、按钮、多发的数据，关掉还东西），`MenuPainter`，`GuiGraphics::map` 画一张地图物品，`Level::settle_map`（拿到手以后才真的建放大的新地图），`ClientboundMapItemData.locked`（现在总是假）。

## Goals / Non-Goals

目标：三种工作方块共用一套菜单，不为制图台写专门的引擎代码。不做的见 proposal。

## Decisions

### D1 对着方块的合成菜单

加 `BlockMenu`，方法和 `EntityMenu` 对应：`may_place`、`result`、`take`、`button`、`extra`、`title`，把 `&Mob` 换成"哪一格、那一格的方块、`&Level`"。`Registrar` 登记菜单类型时带上规则怎么造；`BlockCtx::open_menu` 照旧用。`Container` 里的规则改成两种之一，格子、点击、还东西走现在的代码，不另写一份。

能不能开着照 `AbstractContainerMenu.stillValid`：那一格还是打开时的那种方块，玩家够得到（交互距离加 4）。

不选把制图台做成引擎里写死的 `Menu::Cartography`（铁砧、切石机那样）：织布机、砂轮还要再写两遍，而且界面归模组。

不选让方块带方块实体来存原料：原版关上界面就还给玩家，方块实体会让东西留在里面。

### D2 结果格先显示、拿走才建新图

结果物品的编号带一个标记位（放大是现有的 `ZOOM`，锁住加一个 `LOCK`），拿走时由 `settle_map` 建新的一张、换成新编号（`onCraftedPostProcess`）。放着不拿不会多出地图。标记位不进存档和别的格子：所有从结果格拿走的路（点、Shift、数字键、丢出去、创造模式复制）都在这一次点击里换掉，不等到下一刻：丢出去的地图可能先进漏斗。Shift 一次拿好几份时每份各建一张（原版每份都调一次 `onCraftedBy`），工作台的放大跟着一样。

物品数据那条线（`item-data-accessors`）说 `tag` 照旧是数字，这里不和它冲突；它换成指针时两个标记一起换。

### D3 锁住

`Map` 加 `locked`。锁住的一张是原来那张的抄本：画面、旗帜标记都抄，拿在手里不再画（`inventoryTick` 只在 `!locked` 时 `update`），旗帜也不再检查。带着它的玩家、展示框的标记照常。原来那张不变，拿着原图的人照旧画。

存档里 `MapData` 加一项 `locked`，假的不写，旧存档读进来是没锁。

### D4 界面

照 `CartographyTableScreen`：标题往上 2；中间按放了什么画四种样子（放大、复制两张、锁、原样），放大不了、已经锁住的画叉。地图的画面用新加的 `GuiGraphics::framed_map`（照 `GuiGraphicsExtractor.map`：画旗帜这些展示框里也画的标记和名字，不画玩家的箭头），外面用 `pose` 挪、缩放 0.226、0.34、0.45。现有的 `GuiGraphics::map` 相反，只画玩家的箭头，是 Curios 的小地图用的，不动。锁没锁、比例由 `MapData` 给界面看，不另外发数据。画之前客户端把每个原料格里地图的图（`Arc`）连同原料一起给 `MenuPainter::see_block`，界面留着画。

### D5 声音

`ui.cartography_table.take_result`，拿走时放，同一刻只放一次；位置是方块。

## Risks / Trade-offs

- 三条线都要改"没有界面的工作方块"这条需求 → 留言板已经说好：后合的照 main 的文字改。
- 新接口织布机、砂轮要用 → 先合这一组接口，签名定了就写到留言板。
- 展示框和手上同一张图的标记代码刚改过（旗帜）→ 只加判断，不动次序。

## 性能

锁住的地图少画，不会更慢。菜单只在开着时每刻查一次能不能开着，和现有的一样。不跑分；理由写进 `review.md`。
