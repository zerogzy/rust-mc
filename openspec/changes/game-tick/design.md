# 设计

## D1 `Game::tick` 的形状

```rust
pub fn tick<W: EditWorld>(&mut self, w: &mut W, host: &mut impl Host<W>) -> Ticked
```

- `Host`（`crates/game/src/step.rs`）：这一刻的动作从哪来，和权威一侧要问宿主的事。
  - `input(g, w, awake)`：一刻开头（抄完时刻、数完生物以后）调，交 `PlayerInput`、松开右键。玩家死了、睡着时也调（`awake` 是假），只交按键。
  - `clicks(g, w, busy)`：手上的事开了头（`hands_begin`：吃、搬）以后调，交左右键、中键的动作。`busy` = 手上正忙，这一刻的点击不算数。之后 `Game` 自己走 `hands_end`。
  - 模组载具（`Vehicles`：玩家坐着哪个实体）。
  - `guns(g, w, jumped)`：过渡。枪的这一刻还在 `client`，身体走完以后回调，位置和原来一样。`game-mods` 搬走以后去掉。
  - `NoHost`：没有输入、没有载具。测试和以后没人连着的服务端用。
- 本地现在照旧一边看 `Outcome` 一边发动作；服务端以后在这两个回调里把连接上排着的包倒出来。
- `Ticked`：本地之后要用的。交互的事件（挥手、开界面、吃完……）、事件表 `Show`、有没有挥手命令、口袋电脑的外观、身体那一步之前的位置、捡起来的掉落物。

权威的步骤先后和原来 `Controller::frame` 里的一样，一步不挪。挪的只有本地的：

| 本地的步骤 | 原来在哪 | 现在 |
|---|---|---|
| `ClientTickPre` | 一刻最前 | 不变（`Game::tick` 之前） |
| 轻松建造的点击 | 动作之前 | 不变（`Host::input` 里，还直接写世界，`game-mods` 改成动作） |
| 轻松建造的预览、`PULL`、`BITE`、交互事件的声音粒子 | 动作之后 | `Game::tick` 之后 |
| 模组的客户端每刻事件 | 玩家每刻事件之后 | `Game::tick` 之后（它只读玩家、背包、世界） |
| 夜视仪动画的计时 | 背包升级之后 | `Game::tick` 之后 |
| 手的挥动 | 世界那一步之前 | `Game::tick` 之后，仍在挥手命令之前 |
| 盖子、机器、环境、沉浸工程的声音粒子 | 世界那一步之后、身体之前 | `Game::tick` 之后 |
| 枪的一刻、打印机 | 身体之后 | 原地（`Host::guns`） |
| 指针、蜜蜂声、脚步、粒子、头晕、`ClientTickPost` | 后半 | `Game::tick` 之后 |

挪走的本地步骤都只读权威状态，所以权威状态逐刻不变，用 1.1 的整帧对照守着。声音、粒子看到的是这一刻走完以后的玩家位置（原来有几步看到的是走到一半的），差别在一刻以内。

## D2 输入

`Action::PlayerInput { keys, aim, shift, carry, look }`：`keys` 是 `sim::player::Keys` 整个（原版 `Input` 的七个键加 ParCool 的键）；`aim` 是准星指着哪一格（生物的反应和 ParCool 要看）；`shift`、`carry`、`look` 是原来就有的。变了才发。记在 `Game::hands_on` 里，身体、坐着、骑着、世界那几步读它，不再由调用方传。

- `shift`（算不算潜行：骑着、坐着时按潜行是下来，不算）现在仍由本地算好发来，和 `keys.shift` 并存。服务端要自己算，放到 `prediction`（那一步要重新定移动的包）。
- 骑着时按住空格蓄力、松开起跳：原来 `Controller` 数，现在 `Game` 自己照 `keys.jump` 数（`Game::charge`），不进包。
- 自动跳、双击疾跑的窗口、语言、视距是客户端的设置，放 `Game::client`（原版 `ServerboundClientInformationPacket`），由本地一侧在设置变了的时候写。
- 玩家死了、睡着时本地不走交互那一段，按键照样要到：只发键和准星，别的照上次发的。

移动仍然由 `Game` 算。照「联机的假设」第 3 条改成客户端自己算、上报位置是 `prediction` 的事。

## D3 命令

`Game::command(&mut self, line, w, tr) -> Vec<(String, u32)>`：返回聊天栏要加的几行（文字、颜色）。`tr` 把语言键和参数换成字，由调用方给（服务端以后给自己的语言表，或者改成发可翻译的文字）。三类的先后不变：写死的（FTB Essentials）、模组的、原版的。

- 原版命令引擎的宿主（原来 `vanilla_commands.rs` 的 `Host` 实现）搬进 `game::command`；它要的物品名字从 `Game::cmd.words` 查，查法（`item_name_in`、`lang_key`、`fill`）搬进 `game`。函数文件的每刻是 `Game::command_tick`，在 `Game::tick` 里。存进 `world.json` 的那一份留在 `client`（`game` 没有 `serde_json`），和存档一起搬。
- 写死的指令搬进 `game::essentials`。要开界面的（`/anvil`、`/crafting`、`/enderchest`、`/stonecutter`、`/trashcan`）在权威一侧开好容器，往 `Game::out` 放 `Out::Open`，本地一侧开界面；传送、家、套件直接改 `Game`。快捷栏上方的提示放 `Out::Say`。
- 套件要把物品换成存档里的写法，枪的换算还在 `client`：`Game::codec` 是一对函数指针，本地给完整的（`save::pack`、`save::unpack`），默认的只认名字、个数、磨损、tag。和存档一起搬。
- 颜色常量（`WHITE`、`RED`……）`game::command` 里有一份。
- 补全（`hints`）是读的，入口留在 `client`，以后换成命令树的包。

## D4 关容器

`Game::tick` 的末尾看开着的容器（`Game::menu`）：方块不对了、离开 8 格、规则现算的菜单自己说不行（`menu_still_valid`），就关掉容器，往 `Game::out` 放 `Out::Close`。本地收到再关界面。判断的规则是 `check_screen` 里容器的那一段，原样搬到 `game::still_valid`。指令开的随身界面、手上的工具箱不看。

本地原来每帧查，现在每刻查：界面最多晚不到一刻关，这期间的点击 `Game` 不收（容器已经关了，编号对不上）。

不走容器的界面（告示牌、工作站页、打印机页、口袋电脑）`Game` 不知道开没开着，仍由 `check_screen` 判断。它们的动作（`UiAct`）带着位置，服务端要在收到时查距离，记 `debt.md`。

## D5 装备姿态

`warborn::State::tick` 里算护甲值、穿脱出声的部分搬到 `game::gear`（`Game::gear` 记上一刻穿着什么）。夜视仪翻下来的动画时间留在本地。

## D6 守护

`client` 的 `scenario_game_tick.rs` 读 `camera.rs`：`ticked`（一刻之后本地的那一段）里不许可变借用 `self.game`、不许给它的字段赋值。
`scenario_menu_actions.rs` 的名单去掉 `check_menu`（函数没了）。

## 新依赖

没有。
