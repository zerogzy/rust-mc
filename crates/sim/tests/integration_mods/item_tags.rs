//! 模组 jar 的物品标签照 26.3 `TagLoader` 合并（统一审查第 1 轮 S3）。不是场景测试。

use modtest::modjar::Jars;
use sim::rules::{Rules, build};
use std::io::Write;
use std::path::PathBuf;
use world::reg;

/// 系统临时目录下的 `rmc-test-<进程号>-<序号>-item-tags`，丢掉时删掉。
struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn rules_with(entries: &[(&str, &str)]) -> Rules {
    modtest::install_test_mods();
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = Temp(std::env::temp_dir().join(format!("rmc-test-{}-{n}-item-tags", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    std::fs::create_dir_all(&dir.0).expect("建临时目录");
    let f = std::fs::File::create(dir.0.join("rmc-test-a.jar")).expect("建 jar");
    let mut z = zip::ZipWriter::new(f);
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let toml = "modLoader=\"javafml\"\nloaderVersion=\"[1,)\"\nlicense=\"rmc test\"\n\n[[mods]]\nmodId=\"rmc_test_a\"\nversion=\"1.0\"\n";
    for (name, text) in std::iter::once(&("META-INF/neoforge.mods.toml", toml)).chain(entries) {
        z.start_file(*name, opt).expect("写 zip 条目");
        z.write_all(text.as_bytes()).expect("写 zip 条目");
    }
    z.finish().expect("写完 zip");
    let jars = Jars::scan(&dir.0).unwrap_or_else(|e| panic!("扫假 jar 失败：{e}"));
    build(&jars)
}

fn names(rules: &Rules, tag: &str) -> Vec<String> {
    rules.tag(tag).iter().map(|&i| reg().item_ident(i).expect("标签成员不是物品").as_str().to_string()).collect()
}

#[test]
fn item_tags_like_tag_loader() {
    let log = world::log::Capture::start();
    let rules = rules_with(&[
        // 引用排在后面的文件里才定义的标签
        ("data/rmc_test_a/tags/item/a.json", r##"{"values": ["#rmc_test_a:z", "minecraft:stick"]}"##),
        ("data/rmc_test_a/tags/item/z.json", r##"{"values": ["minecraft:apple"]}"##),
        // 引用原版 planks（下面又给它加了木棍）
        ("data/rmc_test_a/tags/item/b.json", r##"{"values": ["#minecraft:planks"]}"##),
        ("data/minecraft/tags/item/planks.json", r##"{"values": ["minecraft:stick"]}"##),
        // 缺了必需的条目：整个不加载
        ("data/rmc_test_a/tags/item/broken.json", r##"{"values": ["minecraft:stick", "rmc_test_a:nothing_here"]}"##),
        // 坏文件：只丢自己，logs 照旧
        ("data/minecraft/tags/item/logs.json", r##"{"replace": true, "values": ["Bad Id"]}"##),
    ]);
    assert_eq!(names(&rules, "rmc_test_a:a"), ["minecraft:apple", "minecraft:stick"]);
    let planks = names(&rules, "planks");
    assert!(planks.contains(&"minecraft:oak_planks".to_string()) && planks.contains(&"minecraft:stick".to_string()), "planks：{planks:?}");
    let b = names(&rules, "rmc_test_a:b");
    assert!(b.contains(&"minecraft:oak_planks".to_string()) && b.contains(&"minecraft:stick".to_string()), "b 应展开成加过木棍的 planks：{b:?}");
    assert!(rules.tag("rmc_test_a:broken").is_empty(), "缺必需条目的标签不加载");
    assert!(names(&rules, "logs").contains(&"minecraft:oak_log".to_string()), "坏文件不该清掉 logs");
    let lines = log.lines();
    assert!(lines.iter().any(|l| l.contains("rmc_test_a:broken") && l.contains("rmc_test_a:nothing_here")), "{lines:#?}");
    assert!(lines.iter().any(|l| l.contains("minecraft:logs") && l.contains("rmc-test-a.jar")), "{lines:#?}");
}

/// 只有一个格式不对的文件的新物品标签照样存在、是空的，必需地引用它的标签照样加载（26.3 `TagLoader.load`，统一审查第 2 轮 W6）。
#[test]
fn bad_only_file_still_makes_empty_tag() {
    let rules = rules_with(&[
        ("data/rmc_test_a/tags/item/only_bad.json", r##"{"values": ["Bad Id"]}"##),
        ("data/rmc_test_a/tags/item/user.json", r##"{"values": ["#rmc_test_a:only_bad", "minecraft:stick"]}"##),
    ]);
    assert_eq!(names(&rules, "rmc_test_a:user"), ["minecraft:stick"]);
}

/// 原版物品标签从原版原样写法开始合并（统一审查第 2 轮 S10，design.md D9）：模组必需地引用规则表里原来没有的原版标签照样
/// 加载；模组往被别的原版标签引用的原版标签里加东西，引用它的标签跟着有。
#[test]
fn vanilla_item_tags_from_raw_files() {
    let rules = rules_with(&[
        ("data/rmc_test_a/tags/item/needs_axes.json", r##"{"values": ["#minecraft:axes"]}"##),
        ("data/minecraft/tags/item/logs_that_burn.json", r##"{"values": ["rmc_test_a:watcher"]}"##),
    ]);
    assert!(names(&rules, "rmc_test_a:needs_axes").contains(&"minecraft:iron_axe".to_string()), "{:?}", names(&rules, "rmc_test_a:needs_axes"));
    assert!(names(&rules, "logs").contains(&"rmc_test_a:watcher".to_string()), "logs 引用了 #logs_that_burn：{:?}", names(&rules, "logs"));
}

/// 装了带物品标签的模组、但没改到的标签：规则表里原有的每个标签成员不变（和不装模组时一样；按集合比，规则表里原有的
/// 重复成员不算）。
#[test]
fn untouched_item_tags_unchanged() {
    modtest::install_test_mods();
    let base = build(&Jars::empty());
    let rules = rules_with(&[("data/rmc_test_a/tags/item/unrelated.json", r##"{"values": ["minecraft:stick"]}"##)]);
    let mut diff = Vec::new();
    for (t, a) in base.tags() {
        let mut a = a.to_vec();
        let mut b = rules.tag(t).to_vec();
        a.sort();
        a.dedup();
        b.sort();
        b.dedup();
        if a != b {
            diff.push(t.to_string());
        }
    }
    assert!(diff.is_empty(), "这些标签的成员变了：{diff:?}");
}


/// 规则表的标签集合：装了带物品标签的模组以后，只多出 jar 里有文件的标签，原版的其余标签不写回规则表（统一审查第 3 轮 S13，
/// design.md D9；背包、分拣这些按规则表的标签集合办事）。
#[test]
fn only_jar_tags_are_added() {
    modtest::install_test_mods();
    let base = build(&Jars::empty());
    let rules = rules_with(&[("data/rmc_test_a/tags/item/unrelated.json", r##"{"values": ["minecraft:stick"]}"##)]);
    let mut want: Vec<String> = base.tags().map(|(t, _)| t.to_string()).chain(["rmc_test_a:unrelated".to_string()]).collect();
    let mut got: Vec<String> = rules.tags().map(|(t, _)| t.to_string()).collect();
    want.sort();
    got.sort();
    assert_eq!(got, want);
}

/// jar 里没有标签文件时，jar 的配方照样能引用规则表里原来没有的原版标签，用到的标签写回规则表（统一审查第 3 轮 S13）。
#[test]
fn jar_recipe_uses_vanilla_tag_without_tag_files() {
    use sim::item::{Slot, Stack};
    modtest::install_test_mods();
    let base = build(&Jars::empty());
    assert!(base.tag("axes").is_empty(), "前提：规则表里原来没有 axes");
    let log = world::log::Capture::start();
    let rules = rules_with(&[(
        "data/rmc_test_a/recipe/axe_to_diamond.json",
        r##"{"type": "minecraft:crafting_shapeless", "ingredients": ["#minecraft:axes", "minecraft:dirt"], "result": {"id": "minecraft:diamond"}}"##,
    )]);
    let axe: Slot = Stack::named("minecraft:iron_axe", 1);
    let dirt: Slot = Stack::named("minecraft:dirt", 1);
    let out = rules.craft(&[axe, dirt, None, None], 2);
    assert_eq!(out.map(|s| s.id), Stack::named("minecraft:diamond", 1).map(|s| s.id), "{:#?}", log.lines());
    assert!(names(&rules, "axes").contains(&"minecraft:iron_axe".to_string()));
    let mut want: Vec<String> = base.tags().map(|(t, _)| t.to_string()).chain(["axes".to_string()]).collect();
    let mut got: Vec<String> = rules.tags().map(|(t, _)| t.to_string()).collect();
    want.sort();
    got.sort();
    assert_eq!(got, want);
}

// mod-recipes / 换成另一种物品的配方 / 附带的数据跟着走
#[test]
fn transmute_keeps_the_tag() {
    use sim::item::{Slot, Stack};
    modtest::install_test_mods();
    let log = world::log::Capture::start();
    let recipe = |out: &str, more: &str| format!(r##"{{"type": "minecraft:crafting_transmute", "input": ["minecraft:iron_axe", "minecraft:stone_axe"], "material": "#minecraft:axes", "result": {{"id": "{out}"}}{more}}}"##);
    let (good, bad) = (recipe("minecraft:diamond_axe", ""), recipe("minecraft:diamond_axe", r#", "material_count": 2"#));
    let rules = rules_with(&[("data/rmc_test_a/recipe/better_axe.json", &good), ("data/rmc_test_a/recipe/two.json", &bad)]);
    let axe: Slot = Stack::named("minecraft:iron_axe", 1).map(|s| Stack { tag: 7, ..s });
    let gold: Slot = Stack::named("minecraft:golden_axe", 1);
    let out = rules.craft(&[gold, axe, None, None], 2).expect("左右换过来放也行");
    assert_eq!((out.name(), out.count, out.tag), ("diamond_axe", 1, 7));
    let warned = log.lines().iter().filter(|l| l.contains("rmc_test_a:two")).count();
    assert_eq!(warned, 1, "{:#?}", log.lines());
}

// tipped-arrows / 合成药箭（模组 jar 里的 `crafting_imbue`，照 26.3 `ImbueRecipe`：材料能写标签和几样里挑一样，药水内容从中间拷）
#[test]
fn imbue_recipe_from_a_mod_jar() {
    use sim::alchemy::PotionContents;
    use sim::effect::MobEffectInstance;
    use sim::item::{Slot, Stack};
    use sim::vitals::Effect;
    let log = world::log::Capture::start();
    let rules = rules_with(&[(
        "data/rmc_test_a/recipe/imbue_good.json",
        r##"{"type": "minecraft:crafting_imbue", "source": ["minecraft:apple", "minecraft:stick"], "material": "#minecraft:axes", "result": {"id": "minecraft:diamond", "count": 3}}"##,
    )]);
    assert!(!log.has("rmc_test_a:imbue_good"), "{:#?}", log.lines());
    let named = |n: &str| Stack::named(n, 1).unwrap_or_else(|| panic!("没有物品 {n}"));
    let (iron, gold): (Slot, Slot) = (Some(named("minecraft:iron_axe")), Some(named("minecraft:golden_axe")));
    // 周围八格是标签里的两种斧子
    let ring = |centre: Slot| -> [Slot; 9] {
        [iron.clone(), gold.clone(), iron.clone(), gold.clone(), centre, iron.clone(), gold.clone(), iron.clone(), gold.clone()]
    };
    let three = Stack { count: 3, ..named("minecraft:diamond") };

    let contents = PotionContents { custom_color: Some(0x12_3456), custom_effects: vec![MobEffectInstance::new(Effect::Speed, 200, 1)], ..Default::default() };
    for source in ["minecraft:apple", "minecraft:stick"] {
        let mut centre = named(source);
        assert_eq!(rules.craft(&ring(Some(centre.clone())), 3), Some(three.clone()), "{source} 没有药水内容，产出也没有");
        contents.put(&mut centre);
        let out = rules.craft(&ring(Some(centre)), 3).unwrap_or_else(|| panic!("{source} 应合成得出"));
        assert_eq!((out.name(), out.count), ("diamond", 3));
        assert_eq!(PotionContents::of(&out), Some(&contents), "{source}");
    }

    let apple: Slot = Some(named("minecraft:apple"));
    assert_eq!(rules.craft(&ring(iron.clone()), 3), None, "中间不是 source");
    assert_eq!(rules.craft(&ring(None), 3), None, "中间空着");
    for i in (0..9).filter(|&i| i != 4) {
        for wrong in [None, apple.clone()] {
            let mut grid = ring(apple.clone());
            grid[i] = wrong.clone();
            assert_eq!(rules.craft(&grid, 3), None, "第 {i} 格是 {:?}", wrong.map(|s| s.name()));
        }
    }
    assert_eq!(rules.craft(&[iron.clone(), iron.clone(), iron.clone(), apple], 2), None, "背包的 2×2 里合不出来");
}

// tipped-arrows / 合成药箭（写错的 `crafting_imbue`：跳过，各写一条含有配方 id 的警告，别的配方照旧）
#[test]
fn malformed_imbue_recipes_are_skipped() {
    use sim::item::{Slot, Stack};
    let log = world::log::Capture::start();
    let rules = rules_with(&[
        ("data/rmc_test_a/recipe/imbue_no_source.json", r##"{"type": "minecraft:crafting_imbue", "material": "minecraft:dirt", "result": {"id": "minecraft:diamond"}}"##),
        ("data/rmc_test_a/recipe/imbue_no_material.json", r##"{"type": "minecraft:crafting_imbue", "source": "minecraft:apple", "result": {"id": "minecraft:diamond"}}"##),
        ("data/rmc_test_a/recipe/imbue_no_result.json", r##"{"type": "minecraft:crafting_imbue", "source": "minecraft:apple", "material": "minecraft:dirt"}"##),
        ("data/rmc_test_a/recipe/imbue_bad_result.json", r##"{"type": "minecraft:crafting_imbue", "source": "minecraft:apple", "material": "minecraft:dirt", "result": {"id": "rmc_test_a:nothing_here"}}"##),
        // 名字排在坏的后面
        ("data/rmc_test_a/recipe/imbue_ok.json", r##"{"type": "minecraft:crafting_imbue", "source": "minecraft:apple", "material": "minecraft:stick", "result": {"id": "minecraft:diamond"}}"##),
    ]);
    let lines = log.lines();
    for id in ["imbue_no_source", "imbue_no_material", "imbue_no_result", "imbue_bad_result"] {
        assert_eq!(lines.iter().filter(|l| l.contains(&format!("rmc_test_a:{id}"))).count(), 1, "{id}：{lines:#?}");
    }
    assert!(!lines.iter().any(|l| l.contains("rmc_test_a:imbue_ok")), "{lines:#?}");

    let one = |n: &str| -> Slot { Some(Stack::named(n, 1).unwrap_or_else(|| panic!("没有物品 {n}"))) };
    let ring = |centre: Slot, around: Slot| -> [Slot; 9] { std::array::from_fn(|i| if i == 4 { centre.clone() } else { around.clone() }) };
    let (apple, dirt, stick) = (one("minecraft:apple"), one("minecraft:dirt"), one("minecraft:stick"));
    assert_eq!(rules.craft(&ring(apple.clone(), stick), 3), one("minecraft:diamond"), "好的那条照旧");
    for (centre, around) in [(apple.clone(), dirt.clone()), (dirt.clone(), dirt.clone()), (apple.clone(), apple.clone()), (apple, None), (None, dirt)] {
        assert_eq!(rules.craft(&ring(centre, around), 3), None, "坏的几条都没加载");
    }
}
