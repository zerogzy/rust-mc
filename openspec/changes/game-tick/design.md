# 设计

## D1 `Game::tick` 的形状

```rust
pub fn tick<W: EditWorld>(&mut self, w: &mut W, host: &mut dyn Host, acts: impl FnOnce(&mut Game, &mut W)) -> Ticked
```

- `acts`：这一刻的动作从哪来。在"抄时刻、数生物"之后、别的步骤之前调一次，里面调 `Game::act`。本地现在照旧一边看 `Outcome` 一边发；服务端以后在这里把连接上排着的包倒出来。
- `Host`：权威一侧要问宿主的事，只有模组载具（`vehicle_before`、`vehicle_after` 现在要的那个）和"枪的这一刻"（下一个变更去掉）。服务端也要给一个。
- `Ticked`：本地之后要用的。交互的事件（挥手、开界面、吃完……）、事件表 `Show`、移动前的位置和落没落地、捡起来的掉落物、电脑的外观、有没有挥手命令。

步骤的先后和现在 `Controller::frame` 里权威的那些一样，一步不挪。挪的只有本地的：

| 本地的步骤 | 原来在哪 | 现在 |
|---|---|---|
| `ClientTickPre` | 一刻最前 | 不变（`Game::tick` 之前） |
| 轻松建造的预览、`PULL`、`BITE`、交互事件的声音粒子 | 动作之后 | `Game::tick` 之后 |
| 模组的客户端每刻事件 | 玩家每刻事件之后 | `Game::tick` 之后。它交出的命令原来当场执行，现在晚到这一刻末尾 |
| 手的挥动、骑着的蓄力 | 世界那一步之前 | 蓄力在 `Game::tick` 之前算好放进输入；挥动在之后 |
| 盖子、机器、环境、沉浸工程的声音粒子 | 世界那一步之后、身体之前 | `Game::tick` 之后 |
| 枪的一刻 | 身体之后 | 原地不动：经 `Host::guns` 回调，下一个变更搬 |
| 指针、蜜蜂声、脚步、粒子、头晕、`ClientTickPost` | 后半 | `Game::tick` 之后 |

所以权威状态逐刻不变的前提是：挪走的本地步骤不改权威状态。会改的两处单独处理：模组的客户端每刻事件（上表）、`fx.world.tick`（只改粒子）。用 1.1 的整帧对照守着。

## D2 输入

`Action::PlayerInput { keys, jump_power, carry, look }`：`keys` 是 `sim::player::Keys` 整个（原版 `Input` 的七个键加 ParCool 的键），`jump_power` 是骑着时松开空格那一刻的力度（原版 `ServerboundPlayerCommandPacket` 的 `START_RIDING_JUMP` 带的 `data`，这里并进输入）。变了才发。`Game::input` 记着最新的，`body_tick`、`sit_tick`、`steer`、`world_tick` 读它，不再由调用方传。自动跳、双击疾跑的窗口是客户端的设置，放 `Game::opts`，由本地一侧设（以后是 `ServerboundClientInformationPacket`）。

移动仍然由 `Game` 算。照「联机的假设」第 3 条改成客户端自己算、上报位置是 `prediction` 的事。

## D3 命令

`Game::command(&mut self, w, line) -> Reply`，`Reply` 是聊天栏要加的几行（文字、颜色）。三类的先后不变：写死的（FTB Essentials）、模组的、原版的。

- 原版命令引擎的宿主（`vanilla_commands.rs` 的 `Host` 实现）搬进 `game::command`；它要的物品名字改成从 `Game::cmd.words` 查，查法搬进 `game`。
- 写死的指令搬进 `game::essentials`。要开界面的（`/anvil`、`/crafting`、`/enderchest`、`/trashcan` 等）往 `Game::ui_out` 放 `UiOut::Open`，本地一侧开；传送、家、套件直接改 `Game`。提示的字用语言键放进 `Game::out`。
- 颜色：`game` 不认识界面的颜色常量，`Reply` 里用枚举 `Tone { White, Red, Yellow, Rgb(u32) }`，本地换成颜色。
- 补全（`hints`）是读的，留在 `client`，以后换成命令树的包。

## D4 关界面

`Game` 每刻末尾看开着的容器（`Game::menu`）、告示牌、工作站页（`UiAct::View` 记着的那个）：方块不对了、离开 8 格就关掉自己这边的，往 `ui_out` 放 `UiOut::Close`。本地收到再关界面。判断的规则是 `check_screen` 现在那一套，原样搬。口袋电脑"拿着的那台换了"、打印机页也在里面。现算菜单的 `menu_still_valid` 并进来。

本地原来每帧查，现在每刻查：界面最多晚一帧以内的一刻关，这一刻里的点击 `Game` 已经不收（容器已经关了）。

## D5 装备姿态

`warborn::State::tick` 里算护甲值、穿脱出声的部分搬到 `game::gear`（`Game::gear` 记上一刻穿着什么）。夜视仪翻下来的动画时间留在本地。

## D6 成片放置

`Action::Effortless(Build)`：`Build` 是这一次要放、要拆的格子表和用哪一格的东西（`effortless/build.rs` 现在算出来的那份）。`Game` 照现在的规则逐格放、扣东西、记撤销用的原样。撤销、重做也是动作。预览留在本地。

## D7 守护

`scenario_menu_actions.rs` 的名单加上 `camera.rs` 的 `frame`：里面不许直接写 `game.player`、`game.inv`、`game.lv`、`game.mobs`（转头除外，它是输入，`prediction` 时进移动包）。

## 新依赖

没有。
