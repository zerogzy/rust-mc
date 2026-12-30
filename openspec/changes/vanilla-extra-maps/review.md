# 审查和验证记录

## 没有实现时的测试（任务 1.2）

提交 `930801c53`（只有签名和测试），CI 运行 52808146878：release 编译通过，测试 34 个失败，全是新写的，原有的都通过。

| 测试程序 | 失败 | 原因 |
|---|---|---|
| `client`（`scenario_net_maps`） | 8 | 没有探险地图的物品；`unlimited` 没存；标记没有贴图 |
| `server --test scenario`（`net_maps`） | 7 | 物品带的标记没发；图外的标记没画在边上；没有 `player_off_limits` |
| `vanilla_extra --test scenario` | 19 | 没有探险地图的物品 |

`vanilla_extra` 的 19 个都停在「没有物品」，找结构、轮廓这些后面的断言在这一次里没有走到。
