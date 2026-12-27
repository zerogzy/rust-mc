# 自查

照冲刺的做法由主代理自查，没有另开审查子代理。

- 装载的次序和原来的 `client/src/hooks.rs` 一样：扫 jar、桥装 Java 模组、核对、加自带资源、装进全局、建注册表。测试模组仍接在最后，编号不变。
- `server` 库不依赖 `modload`，只有程序用；没有新的外部依赖。
- 场景测试照 `connect.rs` 自己调 `protocol::content::check`，不走客户端的 `Connector`；真的客户端由 `net_acceptance mods` 跑到。

测试（`756c020e`，已合 main `06163d6c`）：server 单元 54 + 场景 250、client 1124，0 败；jvmbridge、modload、modlist、modjar 在 `c286ec05` 上 0 败，那之后没动过它们。

总验收：`mods` 13 项、`mods-ws` 13 项在 `756c020e` 上全过；不装 jar 的 `ws` 13 项、`solo` 5 项在 `c286ec05` 上，`quic` 13 项在 `35ece257` 上全过。

跑的时候见过的失败：`scenario_multiplayer` 有 5 条次 QUIC 握手 3 秒超时，没查实原因，判断是机器忙（见 `demo\联机剩下的.md` 第 31 条）；`falls_back_to_websocket` 找端口撞进 Windows 的保留端口段，改之前的程序也败，已修；`看得见展示框和盔甲架` 是早有的偶发，修正在 D 车。

变异检查 1 处：服务器不读 `mods` 目录，「jar 里的方块两端都有」失败，抓到。
