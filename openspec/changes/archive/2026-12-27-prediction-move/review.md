# prediction-move 自查

## 场景对照

| 场景 | 测试 |
|---|---|
| 走一段两边一样、摔下来、不是数 | client `scenario_player_movement` 三条 |
| 丢了一些、晚到的旧包、穿墙、走得太快、传送 | game `player_movement` 五条 |
| `remote-world`「自己走路」的场景 | server `remote_world`、client `scenario_remote_world`，断言没动 |

## 查出来的

- 骑着、坐着时位置跟着坐骑走，原来写的每刻都会发一次传送。改成照 `remote-world`：骑着时不发。没有测试守着，记在 `debt.md`。
- 放方块前发的 `rmc:look` 会直接改服务端的朝向，会被当成服务端转了他，多发一次传送。加了 `Walk::looked`。没有测试守着，记在 `debt.md`。
- 客户端把底下的 `Position::walked` 只当作“这一刻要不要报”来用，里面的数只有测试看。

## 变异检查

去掉 `Walk::report` 里“旧序号不要”的检查：`晚到的旧包` 失败（停在第 4 步，应该在第 5 步），另外四条照过。已撤回，撤回后整轮重跑。只做了这一处。

## 测试结果

叠在 C 车头 `85904bf0` 上，本机 `protocol`、`game`、`server`、`client` 2089 过 1 败。`sim` 和别的 crate 由 CI 跑（`52023651697`，release 编译过，测试也是 1 败）。

败的都是 `scenario_remote_world::看得见展示框和盔甲架`（`world-objects-sync` 的测试），偶发，展示框布置在没有支撑的地方，服务器会拆掉。修正由 `world-objects-sync` 那边带上 D 车，这里没改。
