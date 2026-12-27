# 自查

- 搜过全部工作区成员里 `selected(None)`、`start(None`、`modload::load(…, None`：靠默认装着 Carry On 的只有 `scenario_carryon::starts_without_carryon_jar` 和 `mods/carryon/tests/integration/jar_carryon.rs`，都改成明写 `carryon`；别的测试本来就按 id 取。
- `net_acceptance` 的模组列表本来就明写着 `carryon`，不用改。
