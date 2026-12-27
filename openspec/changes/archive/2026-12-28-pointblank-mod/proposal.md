# Point Blank（枪械）搬成模组

## Why

枪不是原版的东西，物品、状态机、弹道、画法、改枪和打印机的界面都写死在引擎里，`main.rs`、`camera.rs`、`game`、`server` 到处按"手里是不是枪"分支；家具、手册、投影仪的界面还借着它的界面框架。用户 2026-12-26 定了底层里不是原版的都搬成模组。

## What Changes

- 新模组 `mods/pointblank`（id 照原模组 jar）：物品、配方、弹药、配件、开火结算、榴弹火箭手雷、第一和第三人称的画法、镜子、弹药数、改枪和武器打印机、按键、声音都搬进去，默认不装，玩起来和搬之前一样。
- 模组接口补几个口子：模组按帧画骨骼模型、投影好的特效四边形和镜片开洞；物品当立体模型画；自己画第一人称的手；镜头角度、鼠标快慢、准星、换快捷栏格子的事件；收到就处理的消息；按画面时刻倒回的生物位置。
- 引擎去掉 `world::guns`、`game::guns`、`client::guns`、`Action::Gun`、`Show` 里枪的几样和按"是不是枪"的分支。`guns::ui::Page` 里不是枪的界面（家具、手册、勘测图、投影仪、厨具架）改名留在引擎里，等各自的模组搬。
- **BREAKING**：联机协议去掉枪的弹道和飞行物的包，协议版本加一。

## Capabilities

### New Capabilities

- `pointblank`：装上以后的枪、配件、弹药和武器打印机。
- `mod-models`：模组自己画的骨骼模型和特效。

### Modified Capabilities

- `mod-client-frame`：加镜头角度、鼠标快慢、准星、换格子的事件。
- `mod-payloads`：加收到就处理的消息；枪的那条搬进 `pointblank`。
- `game-authority`、`net-effects`、`lag-compensation`、`multi-player`、`net-screens`：枪的几条搬进 `pointblank`，留下的改成不提枪。
- `mod-events`：加连着生物和玩家一起改的一步、世界每刻末尾的事件、模组打得到玩家。
- `mod-loading`、`net-id-tables`：场景里拿枪举例的改成别的。

## Impact

- `crates/client`（`guns`、`main`、`camera`、`hand`、`player_model`、`people`、`curio`、`entities`、`things`、`gui`、`replica`、`border`、`modworld`、`home`、`manual`、`survey`、`projector`、`kgrack`）、`crates/game`（`guns`、`action`、`state`、`step`、`show`、`stored`、`extra`）、`crates/server`（`effects`、`payloads`、`stack`、`world/save`、`level_server`）、`crates/world`、`crates/sim`（`rules`、打印机方块）、`crates/protocol`、`crates/assets`、`crates/modapi`、`crates/modlist`、`tools/枪械导出`。
- 骨骼模型的画法（`gfx::models`、`guns/look.rs` 里和枪无关的一半）留在引擎，WarBorn 的护甲、物品边框照旧用它。
