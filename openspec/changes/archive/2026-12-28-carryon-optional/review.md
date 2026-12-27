# 自查

- 搜过全部工作区成员里 `selected(None)`、`start(None`、`modload::load(…, None`：靠默认装着 Carry On 的只有 `scenario_carryon::starts_without_carryon_jar` 和 `mods/carryon/tests/integration/jar_carryon.rs`，都改成明写 `carryon`；别的测试本来就按 id 取。
- `net_acceptance` 装默认的加上枪和驯鹿，里面没有一项搬东西，所以不加 `carryon`；以后加搬东西的验收项时要写上。
