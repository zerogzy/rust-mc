# 截图和跑分

## 截图

分支 `4b56122` 编的 release 客户端（2026-12-25 19:41）对 main `51bbf7f` 编的（规划会话在 `rust-mc-wt\interaction` 编的那份，18:13），两边 `run\mods` 都是九个试点 jar，`run\presets\上次.json` 相同。28 个视图两边全部退出码 0、有截图，逐张比过：

| 组 | 视图 | 结果 |
|---|---|---|
| 展示清单 | 16 个 | 差的只有云、动物走到哪、挖下来的碎块；`4-eat` 吃灰烬苹果中不中毒是随机的，main 自己两次也一次中一次没中 |
| `ui` | 5 个 | 差的只有模糊背景里的云 |
| `bridge` | 3 个 | 一样 |
| `bridge2` | 1 个 | 差的只有云 |
| `bridge3` | 3 个 | 一样。`bridge-furniture` 是 Shift 点把圆石搬进走桥的家具，现在经动作、由 Java 的菜单规则搬，结果和 main 相同 |

带容器界面的几张（`3-appleskin-tip`、`5-counter-open`、`bridge-furniture`、`bridge-chest-screen`）不同的像素都在 0.05% 以下。

之后 main 多了 `shaderpack-distant`（改渲染），合进来没有冲突。规划会话说展示清单不用对着新 main 再比，合回后统一走查。

## 跑分

`bench_hooks` 不用跑：`sim` 只给一个枚举加了 `PartialEq`。

客户端 `--bench` 对 main 的一轮合回前没跑：别的会话在排队跑分，照冲刺「2026-12-25 当天的做法」第 2 条放到合回以后，机器空了再补，数字用文档提交补在这里。
