//! 规格 levelgen-placement 里不用官方 jar 的场景测试。
//! 对照数据见 tests/data/features/README.md，全部要求完全相等；其余用自编的小数据。

use levelgen::BiomeKey;
use levelgen::feature::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/features/");
const MIN_Y: i32 = -64;
const HEIGHT: i32 = 384;

fn read(name: &str) -> String {
    std::fs::read_to_string(format!("{DATA}{name}")).unwrap_or_else(|e| panic!("读不了 {name}：{e}"))
}

fn load(files: &[(&str, &str)]) -> Result<FeatureData, String> {
    FeatureData::from_files(files.iter().map(|(path, text)| (*path, text.as_bytes()))).map_err(|e| e.0)
}

/// 场景：顺序取数
#[test]
fn random_sequence() {
    let text = read("random.txt");
    let (mut lines, mut draws) = (0, 0);
    for line in text.lines() {
        lines += 1;
        let mut words = line.split_whitespace();
        assert_eq!(words.next(), Some("random"), "认不出的行：{line}");
        let head: Vec<i64> = words.by_ref().take(4).map(|w| w.parse().unwrap()).collect();
        let [seed, x, z, want] = head[..] else { panic!("行太短：{line}") };
        let mut random = WorldgenRandom::new(seed);
        let decoration = random.set_decoration_seed(seed, x as i32, z as i32);
        assert_eq!(decoration, want, "种子 {seed} ({x}, {z}) 的装饰种子");

        let mut segment = "";
        for (i, word) in words.enumerate() {
            let (kind, want) = word.split_once(':').unwrap();
            if kind == "feature" {
                let (index, step) = want.split_once('/').unwrap();
                random.set_feature_seed(decoration, index.parse().unwrap(), step.parse().unwrap());
                segment = want;
                continue;
            }
            assert!(!segment.is_empty(), "取数前没有设地物种子：{line}");
            draws += 1;
            // 浮点比二进制位。
            let got = match kind {
                "int" => random.next_int().to_string(),
                "long" => random.next_long().to_string(),
                "bool" => random.next_boolean().to_string(),
                "float" => format!("{:x}", random.next_float().to_bits()),
                "double" => format!("{:x}", random.next_double().to_bits()),
                "gaussian" => format!("{:x}", random.next_gaussian().to_bits()),
                _ => {
                    let bound = kind.strip_prefix("bounded/").unwrap_or_else(|| panic!("认不出的取数 {word}"));
                    random.next_int_bounded(bound.parse().unwrap()).to_string()
                }
            };
            assert_eq!(got, want, "种子 {seed} ({x}, {z}) 地物 {segment}，第 {i} 项 {kind}");
        }
    }
    assert!(lines > 0 && draws > 0, "random.txt 是空的");
}

/// 场景：整数和高度提供器
#[test]
fn int_and_height_providers() {
    let text = read("providers.txt");
    let context = || HeightContext { min_y: MIN_Y, height: HEIGHT, sea_level: 63 };
    let mut count = BTreeMap::new();
    let mut wrong = Vec::new();
    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        assert_eq!(words.len(), 3 + 40 + 1, "行的项数不对：{line}");
        let (kind, json) = (words[0], words[1]);
        let mut random = WorldgenRandom::new(words[2].parse().unwrap());
        let want: Vec<i32> = words[3..43].iter().map(|w| w.parse().unwrap()).collect();
        let next: i64 = words[43].strip_prefix("next:").unwrap().parse().unwrap();
        let got: Vec<i32> = match kind {
            "int" => {
                let p: IntProvider = json.parse().unwrap_or_else(|_| panic!("解析不了 {json}"));
                (0..40).map(|_| p.sample(&mut random)).collect()
            }
            "height" => {
                let p: HeightProvider = json.parse().unwrap_or_else(|_| panic!("解析不了 {json}"));
                (0..40).map(|_| p.sample(&mut random, context())).collect()
            }
            _ => panic!("认不出的行：{line}"),
        };
        *count.entry(kind).or_insert(0) += 1;
        let got_next = random.next_long();
        if got != want || got_next != next {
            wrong.push(format!("{kind} {json} 种子 {}\n  得 {got:?} next {got_next}\n  应 {want:?} next {next}", words[2]));
        }
    }
    assert!(count.contains_key("int") && count.contains_key("height"), "providers.txt 缺一类：{count:?}");
    assert!(wrong.is_empty(), "{} 条对不上：\n{}", wrong.len(), wrong.join("\n"));
}

const STONE_FEATURE: (&str, &str) =
    ("data/example/worldgen/feature/plain.json", r#"{"type":"minecraft:simple_block","to_place":{"id":"minecraft:stone"}}"#);

/// 场景：不认识的类型
#[test]
fn unknown_types() {
    // (说明, 出错的文件, 内容（TYPE 是待换的类型）, 认识的类型)
    let cases = [
        (
            "整数提供器",
            "placed_feature/bad_int",
            r#"{"feature":"example:plain","placement":[{"type":"minecraft:count","count":{"type":"TYPE","min_inclusive":1,"max_inclusive":2}}]}"#,
            "minecraft:uniform",
        ),
        (
            "高度提供器",
            "placed_feature/bad_height",
            r#"{"feature":"example:plain","placement":[{"type":"minecraft:height_range","height":{"type":"TYPE","min_inclusive":{"absolute":1},"max_inclusive":{"absolute":2}}}]}"#,
            "minecraft:uniform",
        ),
        (
            "写在地物里的方块状态提供器",
            "feature/bad_inline_state",
            r#"{"type":"minecraft:simple_block","to_place":{"type":"TYPE","rules":[{"if_true":{"type":"minecraft:solid"},"then":{"id":"minecraft:stone"}}]}}"#,
            "minecraft:rule_based",
        ),
        (
            "单独成文件的方块状态提供器",
            "block_state_provider/bad_state",
            r#"{"type":"TYPE","rules":[{"if_true":{"type":"minecraft:solid"},"then":{"id":"minecraft:stone"}}]}"#,
            "minecraft:rule_based",
        ),
        (
            "谓词",
            "placed_feature/bad_predicate",
            r#"{"feature":"example:plain","placement":[{"type":"minecraft:block_predicate_filter","predicate":{"type":"minecraft:not","predicate":{"type":"TYPE"}}}]}"#,
            "minecraft:solid",
        ),
        ("修饰器", "placed_feature/bad_modifier", r#"{"feature":"example:plain","placement":[{"type":"TYPE"}]}"#, "minecraft:in_square"),
        ("地物", "feature/bad_feature", r#"{"type":"TYPE","to_place":{"id":"minecraft:stone"}}"#, "minecraft:simple_block"),
    ];
    for (what, file, template, known) in cases {
        let (kind, stem) = file.split_once('/').unwrap();
        let path = format!("data/example/worldgen/{file}.json");
        let parse = |ty: &str| -> Result<(), String> {
            let text = template.replace("TYPE", ty);
            let user = format!(r#"{{"type":"minecraft:simple_block","to_place":"example:{stem}"}}"#);
            let mut files = vec![STONE_FEATURE, (path.as_str(), text.as_str())];
            if kind == "block_state_provider" {
                files.push(("data/example/worldgen/feature/uses_state.json", &user));
            }
            let data = load(&files)?;
            match kind {
                "placed_feature" => data.placed_feature(&format!("example:{stem}")).map(|_| ()),
                "feature" => data.feature(&format!("example:{stem}")).map(|_| ()),
                _ => data.feature("example:uses_state").map(|_| ()),
            }
            .map_err(|e| e.0)
        };
        // 先确认换成认识的类型就读得进来，错误只来自那个类型。
        parse(known).unwrap_or_else(|e| panic!("{what}：类型换成 {known} 应该读得进来，却报错：{e}"));
        let error = parse("example:nope").expect_err(&format!("{what}：不认识的类型没有报错"));
        assert!(error.contains(stem), "{what}：错误里没有文件名 {stem}：{error}");
        assert!(error.contains("example:nope"), "{what}：错误里没有类型：{error}");
    }
}

fn steps(list: &[&[&str]]) -> Vec<Vec<String>> {
    list.iter().map(|step| step.iter().map(|s| s.to_string()).collect()).collect()
}

/// 场景：次序成环
#[test]
fn order_cycle() {
    let ab = steps(&[&[], &["example:a", "example:b"]]);
    let ba = steps(&[&[], &["example:b", "example:a"]]);
    assert!(sort_features(&[&ab, &ba]).is_err(), "两个清单次序相反，应该报错");
    // 绕三个清单的环。
    let bc = steps(&[&[], &["example:b", "example:c"]]);
    let ca = steps(&[&[], &["example:c", "example:a"]]);
    assert!(sort_features(&[&ab, &bc, &ca]).is_err(), "a→b→c→a 应该报错");

    // 正例，按 FeatureSorter 手算：编号 a0 b1 d2 y3 x4 c5；
    // 边 a→b、b→d、d→y、y→x、c→b、b→x；从 a 深搜的后序是 x y d b a，再是 c，倒过来 c a b d y x。
    let first = steps(&[&["example:a", "example:b", "example:d"], &["example:y", "example:x"]]);
    let second = steps(&[&["example:c", "example:b"], &["example:x"]]);
    let order = sort_features(&[&first, &second]).map_err(|e| e.0).expect("不成环却报错");
    let want = steps(&[&["example:c", "example:a", "example:b", "example:d"], &["example:y", "example:x"]]);
    assert_eq!(order, want);
}

/// 树高固定 5、树叶半径 2 高 3 的直树干树。
const MY_TREE: &str = r#"{
  "type": "minecraft:tree",
  "below_trunk_provider": {"id": "minecraft:dirt"},
  "decorators": [],
  "foliage_placer": {"type": "minecraft:blob_foliage_placer", "height": 3, "offset": 0, "radius": 2},
  "foliage_provider": {"id": "minecraft:oak_leaves", "properties": {"distance": "7", "persistent": "false", "waterlogged": "false"}},
  "ignore_vines": true,
  "minimum_size": {"type": "minecraft:two_layers_feature_size"},
  "trunk_placer": {"type": "minecraft:straight_trunk_placer", "base_height": 5, "height_rand_a": 0, "height_rand_b": 0},
  "trunk_provider": {"id": "minecraft:oak_log", "properties": {"axis": "y"}}
}"#;

const SOLID_TAG: &str = r#"{"values":["minecraft:grass_block","minecraft:dirt","minecraft:stone","minecraft:oak_log","minecraft:oak_leaves"]}"#;
const SOLID_NO_LEAVES_TAG: &str = r#"{"values":["minecraft:grass_block","minecraft:dirt","minecraft:stone","minecraft:oak_log"]}"#;

/// 场景：别的命名空间
#[test]
fn other_namespace() {
    let data = load(&[
        ("data/example/worldgen/feature/my_tree.json", MY_TREE),
        (
            "data/example/worldgen/placed_feature/my_tree_placed.json",
            r#"{"feature":"example:my_tree","placement":[{"type":"minecraft:count","count":1},{"type":"minecraft:heightmap","heightmap":"MOTION_BLOCKING"}]}"#,
        ),
        ("data/minecraft/tags/block/leaves.json", r#"{"values":["minecraft:oak_leaves"]}"#),
        ("data/minecraft/tags/block/logs.json", r#"{"values":["minecraft:oak_log"]}"#),
        ("data/minecraft/tags/block/replaceable_by_trees.json", r##"{"values":["#minecraft:leaves","minecraft:short_grass"]}"##),
        ("data/minecraft/tags/block/blocks_motion.json", SOLID_TAG),
        ("data/minecraft/tags/block/blocks_motion_no_leaves.json", SOLID_NO_LEAVES_TAG),
        ("data/minecraft/tags/block/blocks_motion_in_heightmap.json", SOLID_TAG),
        ("data/minecraft/tags/block/blocks_motion_in_heightmap_no_leaves.json", SOLID_NO_LEAVES_TAG),
        ("data/minecraft/tags/block/dirt.json", r#"{"values":["minecraft:grass_block","minecraft:dirt"]}"#),
    ])
    .expect("自编数据读不进来");
    assert!(data.feature_names().iter().any(|n| n == "example:my_tree"), "{:?}", data.feature_names());
    assert!(data.placed_names().iter().any(|n| n == "example:my_tree_placed"), "{:?}", data.placed_names());
    data.feature("example:my_tree").map_err(|e| e.0).expect("按名字取不到地物");
    let placed = data.placed_feature("example:my_tree_placed").map_err(|e| e.0).expect("按名字取不到放置配置");

    // 平地：y=63 是草方块，下面是石头，树从 y=64 长起。
    let (grass, stone) = (State::by_name("minecraft:grass_block").unwrap(), State::by_name("minecraft:stone").unwrap());
    let chunk = |cx: i32, cz: i32| {
        Arc::new(FeatureChunk::from_fn(&data, [cx, cz], MIN_Y, HEIGHT, |_, y, _| match y {
            63 => grass,
            64.. => State::AIR,
            _ => stone,
        }))
    };
    let chunks: [Arc<FeatureChunk>; 9] = std::array::from_fn(|i| chunk(i as i32 % 3 - 1, i as i32 / 3 - 1));
    let biome = |_: i32, _: i32, _: i32| BiomeKey::of("minecraft:plains");
    let mut region = Region::new(&data, chunks, 0, 63, &biome);
    let (x, z) = (5, 9);
    let mut random = WorldgenRandom::new(1);
    assert!(placed.place(&data, &mut region, &mut random, BlockPos::new(x, MIN_Y, z)), "树没放成");

    let (mut logs, mut leaves, mut others) = (Vec::new(), BTreeSet::new(), Vec::new());
    for (p, state) in region.changes() {
        let name = state.name();
        if name.starts_with("minecraft:oak_log") {
            logs.push((p.x, p.y, p.z));
        } else if name.starts_with("minecraft:oak_leaves") {
            leaves.insert((p.x, p.y, p.z));
        } else {
            others.push((name, (p.x, p.y, p.z)));
        }
    }
    logs.sort();
    assert_eq!(logs, (64..69).map(|y| (x, y, z)).collect::<Vec<_>>(), "树干的位置");
    assert_eq!(others, [("minecraft:dirt".to_string(), (x, 63, z))], "树干底下换成泥土，别处不动");

    // 树叶从上到下四层，半径 1、1、2、2；四角随机，最上面一层没有角。
    let (mut must, mut may) = (BTreeSet::new(), BTreeSet::new());
    for (y, r) in [(69, 1), (68, 1), (67, 2), (66, 2)] {
        for dx in -r..=r {
            for dz in -r..=r {
                let p = (x + dx, y, z + dz);
                if logs.contains(&p) {
                    continue;
                }
                if i32::abs(dx) != r || i32::abs(dz) != r {
                    must.insert(p);
                    may.insert(p);
                } else if y != 69 {
                    may.insert(p);
                }
            }
        }
    }
    assert!(must.is_subset(&leaves), "少了树叶：{:?}", must.difference(&leaves).collect::<Vec<_>>());
    assert!(leaves.is_subset(&may), "多了树叶：{:?}", leaves.difference(&may).collect::<Vec<_>>());
}

/// 场景：引用不存在
#[test]
fn missing_reference() {
    let data = load(&[
        STONE_FEATURE,
        ("data/example/worldgen/placed_feature/good_ref.json", r#"{"feature":"example:plain","placement":[]}"#),
        ("data/example/worldgen/placed_feature/bad_ref.json", r#"{"feature":"example:missing","placement":[]}"#),
    ])
    .expect("读文件这一步不该失败");
    assert!(data.placed_feature("example:good_ref").is_ok(), "引用存在的那个应该读得进来");
    let error = data.placed_feature("example:bad_ref").map(|_| ()).expect_err("引用的地物没有文件，应该报错").0;
    assert!(error.contains("bad_ref"), "错误里没有引用它的文件：{error}");
    assert!(error.contains("example:missing"), "错误里没有缺的名字：{error}");
}
