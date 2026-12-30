# 设计

## D1 类型

都是包着编号的 `Copy` 类型，下一个变更里换成共享的指针，用的地方不用再改：

- `Name`：`Name::new(&str)`、`as_str()`、`is_empty()`，默认是没有名字。用在 `Stack::title`、`BlockEntity::title`、`MapBanner::name`、界面记的标题。
- `Comps`：`Comps::new(Patch)`、`is_empty()`，内容用 `components::patch(&Comps)` 读。
- `FireworkRef`：`FireworkRef::new(&Firework)`、`get()`。用在 `Rocket`、`Event::Firework`。
- `Name`、`Comps` 另有不进文档的 `number()`、`of_number()`，只给桥把编号交给 Java 用（和 `server` 的一个查编号的测试），下一个变更换成句柄。
- `Stack::tech() -> Option<&ItemData>`、`with_tech`、`without_tech`；`Stack::firework()`、`with_firework`。

返回的借用跟着 `self`，不是 `'static`：下一个变更里数据会释放，现在就让编译器查出留着不放的地方。

`tag` 照旧是数字，容器的内容编号也还在里面。

## D2 隐式复制

在本地临时去掉 `Copy`，按编译错误逐个 crate 改：只读的改成借用，要一份的写 `clone()`，改完把 `Copy` 放回去再提交。`clone()` 用脚本按编译器报的位置加，写之前核对那一段文字，写完再编译、看 `git diff`。

合回之前别的线新写的隐式复制照样编得过，留到下一个变更改。

## D3 性能

`Copy` 类型的 `clone()` 编出来和复制一样。挖方块、爆炸、自然生成、随机刻和客户端跑分照 `docs/bench-noise.md` 的判法和 main 比，差不超过记录的波动；数字给 `item-data-ownership` 当基线。
