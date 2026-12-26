# 自查

照冲刺的做法由主代理自查，没有另开审查子代理。

- 装载的次序和原来的 `client/src/hooks.rs` 一样：扫 jar、桥装 Java 模组、核对、加自带资源、装进全局、建注册表。测试模组仍接在最后，编号不变。
- `server` 库不依赖 `modload`，只有程序用；没有新的外部依赖。
- 场景测试照 `connect.rs` 自己调 `protocol::content::check`，不走客户端的 `Connector`；真的客户端由 `net_acceptance mods` 跑到。

测试：（跑完填）

变异检查：（跑完填）
