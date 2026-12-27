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
    // 农夫琐事2（外观在 assets/data/farm.bin）
    ("mature_compost", 64, 8, "熟肥", "Mature Compost"),
    ("truffle", 64, 7, "松露", "Truffle"),
    ("fried_egg", 64, 7, "煎蛋", "Fried Egg"),
    ("milk_bottle", 16, 7, "奶瓶", "Milk Bottle"),
    ("water_bottle", 16, 7, "水瓶", "Water Bottle"),
    ("sugar_syrup", 16, 8, "糖浆瓶", "Sugar Syrup Bottle"),
    ("partial_milk_bucket_1", 1, 5, "未满的奶桶", "Partial Milk Bucket"),
    ("partial_milk_bucket_2", 1, 5, "未满的奶桶", "Partial Milk Bucket"),
    ("partial_water_bucket_1", 1, 5, "未满的水桶", "Partial Water Bucket"),
    ("partial_water_bucket_2", 1, 5, "未满的水桶", "Partial Water Bucket"),
    ("wooden_sickle", 1, 5, "木镰刀", "Wooden Sickle"),
    ("stone_sickle", 1, 5, "石镰刀", "Stone Sickle"),
    ("copper_sickle", 1, 5, "铜镰刀", "Copper Sickle"),
    ("iron_sickle", 1, 5, "铁镰刀", "Iron Sickle"),
    ("golden_sickle", 1, 5, "金镰刀", "Golden Sickle"),
    ("diamond_sickle", 1, 5, "钻石镰刀", "Diamond Sickle"),
    ("shepherd_staff", 1, 5, "牧羊杖", "Shepherd Staff"),
    ("scarecrow", 16, 3, "稻草人", "Scarecrow"),
    ("rat_spawn_egg", 64, 9, "老鼠刷怪蛋", "Rat Spawn Egg"),
    ("sparrow_spawn_egg", 64, 9, "麻雀刷怪蛋", "Sparrow Spawn Egg"),
];

/// 不进创造模式物品栏的：空白的已填地图没有意义，没装满的桶要靠挤奶、分装才有。
pub fn hidden(name: &str) -> bool {
    name == "filled_map" || name.starts_with("partial_")
}

/// 会用坏的：(名字, 耐久)。
pub const DURABLE: &[(&str, u16)] = &[
    ("elytra", 432),
    ("carrot_on_a_stick", 25),
    ("wooden_sickle", 59),
    ("stone_sickle", 131),
    ("copper_sickle", 190),
    ("iron_sickle", 250),
    ("golden_sickle", 32),
    ("diamond_sickle", 1561),
    ("shepherd_staff", 256),
];
