# 自查

照冲刺的做法由主代理自查，没有另开审查子代理。

合几层时发现、当场改掉的：

1. 换快捷栏和放方块在同一刻时，换的包会排在放的后面，服务器用错手里的东西。攒着的动作改成在 `predict` 之前发。
2. 选取实体的包，`net-inventory` 用原始编号，`prediction-blocks` 用线上编号，合起来会选错。统一成 `wire`、`unwire`。
3. `replica.inventory.screens` 没有人取，箱子的内容到了，界面不开。由 `App::remote_screen` 开、关。
4. 服务器关掉容器以后，界面关闭时又会发一次 `ContainerClose`，服务端不看编号，会关掉刚打开的下一个。编号对不上的不发。
5. 准星指不到别的玩家，打不到人。`Interact::people`。

测试（`0aa42be3`，本机）：server 单元 54、场景 247，client 1117 passed，game、sim 全部，0 败。总验收 QUIC 13 项、WebSocket 13 项、单人 5 项全过。

变异检查：准星不算别的玩家（去掉 `chain(people)`），`指着别的玩家`、`死了的玩家指不到` 两条败，抓到。上面第 1、4 条没有单独的测试，记在 debt.md。
