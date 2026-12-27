# net-inventory 设计

草稿（命令乙，2026-12-27，照 `7f71969b` 前后的代码写）。开分支时照最新 main 再核一遍。

## 现在的样子

- `Game::act(Action)` 已经是唯一的改法，`Action` 里容器那几样的字段和原版的包一一对应（`action.rs`）。
- `Container`（`game/src/menu/mod.rs`）：`slots` 的下标就是原版的格子编号，`bag`、`data` 每次用之前照世界抄。
- `Screen::refresh` 每帧 `clone_from(&game.menu)`，再用 `Port::look` 对着世界算一遍；`Panel::sync` 也在这里读世界。
- `Inventory` 每人一份（`Someone`），`Game::as_player` 换上来以后 `game.inv`、`game.menu` 就是那个人的。

## D1 服务端：比出变化再发（`server/src/sync/inventory.rs`）

`Seen` 记着这个玩家那边是什么样：

| 字段 | 说明 |
|---|---|
| `id`、`state_id` | 开着的容器编号；每发一次内容加一，照 `incrementStateId`（到 32767 回 0） |
| `slots: Vec<Slot>`、`carried` | 每个格子、鼠标上的 |
| `data: Vec<u16>` | 数值 |
| `own: [Slot; 41]`、`curios`、`selected` | 背包自己的格子、饰品栏、快捷栏第几格 |

`send` 的次序：

1. `game.menu.id` 换了：不是 0 就发打开（D2），接着整份内容和全部数值；变成 0 且不是他自己关的，发 `container_close`。
2. 编号没换：逐格比 `menu.get(inv, slots[i])`，变了的发 `container_set_slot`；格子个数变了（饰品栏翻开、换了蓝图）发整份。
3. 鼠标上的变了发 `set_cursor_item`；数值变了发 `container_set_data`。
4. 背包里这个容器没有列出来的格子（箱子开着时的护甲、副手、饰品栏）变了，发 `set_player_inventory`。编号照原版 `Inventory`：0～35，36～39 脚腿胸头，40 副手；饰品栏从 64 起，原版用不到这一段。已经由容器的格子发过的不重发，两边记的是同一份 `own`。
5. 快捷栏格子由服务端改了的发 `set_held_slot`；他自己换的（`set_carried_item`）不发回去。

和原版不同的一处：箱子开着时护甲变了，原版要等关掉才看得到，这里当场发。原因是快捷栏和手上的画面都读副本，不能有一段时间是旧的。

`triggerSlotListeners`（进度、准则）在 `Game` 里早就有了，不归这里。

## D2 打开

- 一律发 `advanced_open_screen`（NeoForge 的，编号、标题、附加数据），附加数据是哪一种容器、方块状态的编号和一到两个位置。界面要靠它们知道画哪种方块、机器在哪、双箱的另一半在哪。原版发的是 `open_screen` 和 `menu` 注册表的编号，本项目还没有这张表，记 `debt.md`。
- `Container` 在客户端这一份由附加数据建，格子表用同一个 `Container::list`，两边的编号因此相同；模组的 `MenuLogic` 两边都有。
- 专用服务器上没有客户端的界面代码听 `Event::Open`：由 `server::action::opened` 照它调 `Game::open_menu`。告示牌、电脑这些不是容器的不在这里。
- 收到的内容比自己的格子多：多出来的不要。

## D3 客户端的副本（`client/src/replica/inventory.rs`）

- `inv: Inventory`、`menu: Container`、`state_id`。收到格子时按 `slots[i]` 写进 `inv` 或 `menu.bag`，结果格写进 `menu.result`。编号对不上的包丢掉，照 `ClientPacketListener`。
- 拾取的弹跳由副本自己算，照 `handleContainerSetSlot`：原来是空的，或者个数变多了，设 5；每刻减一。
- 合成能合出哪几种（挑结果的列表）由副本照自己的合成格算，`limited_crafting` 的配方表照 `recipe_book_add`（没有同步的先只算能不能合，记 `debt.md`）。
- 联机时打开、关掉界面由收到的包触发（`Items::screens`）；单人照旧走 `take_opened`、`Camera::close`。

## D4 上行

`server/src/action.rs`：`read(&Received) -> Option<Result<Action, Reason>>`，`write(&Action) -> Option<AnyPacket>`，两边共用一张对照表：

| 动作 | 包 | 服务端先查什么 |
|---|---|---|
| `ContainerClick` | `container_click` | 编号；旁观、死了整份重发；格子编号在不在范围里；`state_id` 对不上时处理完整份重发 |
| `ContainerClose` | `container_close` | 照原版不看编号，关掉开着的 |
| `ContainerButtonClick` | `container_button_click` | 编号、旁观 |
| `PlaceRecipe` | `place_recipe` | 编号、旁观 |
| `RenameItem` | `rename_item` | 50 个字以内（已有） |
| `ContainerSlotStateChanged` | `container_slot_state_changed` | 编号、旁观 |
| `SetCreativeModeSlot` | `set_creative_mode_slot` | 创造模式；个数不超过上限；格子 1～45 |
| `SetCarriedItem` | `set_carried_item` | 0～8，别的不理 |
| `PickItemFromBlock`、`PickItemFromEntity` | 同名 | 够得着 |
| 丢东西、换副手 | `player_action` | 旁观 |

- 收到的先进 `inbox`，和聊天、命令排在同一个队里，按收到的先后办，用 `Game::as_player` 换上发的那个人。
- 点击处理完：先把客户端说它那边是什么样的（`changed_slots`、`carried_item`）写进 `Seen`，再比，照 `handleContainerClick`。这一版客户端不预测，写的是它现在真的看到的，所以变了的都会发回去。
- 不认的内容（编号对不上、格子越界）照原版不理，不断开；包本身解不开才断开。

## D5 单人走一个来回

2026-12-27 04:15 改：照联机丙的约定（`remote-world`），界面照旧读 `Controller::game`。

- 单人：`game` 就是权威，`Port` 照旧直接调 `Game::act`，不绕包。副本照样收包，只用来核对，画面不读它。
- 连着别人的服务器：`game` 是影子，动作进 `Game::outbox`，由 `server::action::write` 写成包；收完包调 `Items::shadow` 写进影子的 `inv`、`menu`、`lv.packs`。
- 影子的 `Container::remote` 是 true：`refresh` 照旧读机器的规则、排格子、算能合出哪几种，但不从影子世界抄格子和数值，结果格也用服务端的。

原先想让单人也走一个来回、界面全部改读副本：`main.rs` 有一百多处要改，赶不上 B 车，记 `debt.md`。

## D6 准星提示的蜂箱

不在这个变更里做，记 `debt.md`：`Controller::hive_care` 读准星指着的蜂箱里几只蜜蜂、几份口粮，联机时影子里没有，提示显示 0 只。

## 和别的线的关系

- `net-id-tables`（联机丁）：物品堆的编码。它没合回之前，这里用和 `entity-sync` 的 `put_stack` 一样的写法（本进程表里的编号，只有内存连接对），留一个函数，换的时候只换这一处。
- `entity-sync`（联机甲）：先合回；`Local::sync`、`Replica::packet` 照它的样子加一支。
- `dedicated-world`（联机丙）在搬 `save.rs`、`session.rs`：不碰这两个文件。
- `prediction`（联机甲）：填上 `container_click` 的预测内容。

## 风险

- `main.rs` 里读 `game.inv` 有 111 处，大半是测试视图在摆东西，那些是权威一侧的写，不改；画帧、按键两类要逐处分。用守护测试兜住：渲染和界面文件里直接读的，不在名单里就失败。
- 每帧重算结果格现在靠"合成格没变就不算"，副本也用同一个 `calc`，不会每帧翻配方。
- 逐刻比 45～90 个格子，`Stack` 是 20 字节左右的 `Copy`，一个玩家一刻不到 1 微秒，不做脏标记。
