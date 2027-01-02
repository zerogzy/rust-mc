# 源码核对与审查

## 1.1

- 已读稳定性能清单。检查 Tab::items、stacks、Screen::refresh_grid、分类提示与翻页、RecipeSource::items、CreativeTab 注册和 creative_stacks。旧注册结构不变，已有 mod_tab_opens_on_the_second_page、scenario_enchantments、模组页与菜单操作轨迹的断言保留。
- 子进程中性模组登记两页，固定两种组件值，测试分类、搜索、取走、悬停归属和刷新。非法数量、缺锚点、重复键及插入顺序用固定输入。附魔书复用已有材料、搜索与换表场景。
- Stack::same 比编号、损耗、标签和共享物品数据，不比数量。已在留言板向物品数据线核对。
