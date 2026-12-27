//! 后加的物品：接在注册表后面，编号不能变，所以新的只能加在最后。
//! 大多是原版的（外观在 jar 里，英文名 / 中文名也用 jar 里的）。

/// (名字, 一格最多几个, 放进创造模式哪一页, 中文名, 英文名)；名字空着 = 用原版语言文件里的。
pub const ITEMS: &[(&str, u8, usize, &str, &str)] = &[
    ("elytra", 1, 5, "", ""),
    ("firework_rocket", 64, 5, "", ""),
    ("firework_star", 64, 8, "", ""),
    ("compass", 64, 5, "", ""),
    ("clock", 64, 5, "", ""),
    ("map", 64, 5, "", ""),
    ("filled_map", 64, 5, "", ""),
    ("item_frame", 64, 3, "", ""),
    ("glow_item_frame", 64, 3, "", ""),
    ("armor_stand", 16, 3, "", ""),
    ("lead", 64, 5, "", ""),
    ("saddle", 1, 5, "", ""),
    ("carrot_on_a_stick", 1, 5, "", ""),
    ("bee_spawn_egg", 64, 9, "", ""),
];

/// 不进创造模式物品栏的：空白的已填地图没有意义。
pub fn hidden(name: &str) -> bool {
    name == "filled_map"
}

/// 会用坏的：(名字, 耐久)。
pub const DURABLE: &[(&str, u16)] = &[
    ("elytra", 432),
    ("carrot_on_a_stick", 25),
];
