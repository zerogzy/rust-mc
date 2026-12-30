//! 场景测试：vanilla-extra-workstations（村民的工作方块）里不读官方 jar 的。读 jar 的在 `workstations_jar`；
//! 「不装就没有」在 sim 的场景测试 `vanilla_extra_workstations`；界面标题、存盘、贴图在 client 的 `scenario_vanilla_extra`。

use crate::vanilla_extra::{game, setup};
use modapi::{BellRing, Cmd, DVec3, IVec3, ModDef, Prio};
use modtest::sim;
use modtest::{Game, RulesDir, block, stack};
use sim::level::{BlockEntity, Event, Kind, View, kind};
use sim::place::{DOWN, E, Edits, N, S, UP, Use, W, vec};
use sim::rules::mine_speed;
use sim::uses::{Did, Hand, Menu};
use std::cell::RefCell;
use world::blocks::{Box6, reg};
use world::{AIR, BlockId, STONE};

/// 九种工作方块。
pub const NAMES: [&str; 9] = ["smoker", "blast_furnace", "cartography_table", "fletching_table", "smithing_table", "loom", "grindstone", "lectern", "brewing_stand"];

/// 测试的方块放在这一格：不挨着玩家，下面是石头地面。
const AT: IVec3 = IVec3::new(3, 64, 0);

/// `name` 的默认状态改掉几个属性。
fn state(name: &str, props: &[(&str, &str)]) -> BlockId {
    setup();
    props.iter().fold(block(name), |s, (k, v)| {
        let next = reg().with(s, k, v);
        assert_eq!(reg().get(next, k), Some(*v), "{name} 应有 {k}={v}");
        next
    })
}

fn prop(g: &Game, p: IVec3, name: &str) -> Option<&'static str> {
    reg().get(g.world.block(p), name)
}

/// 在这局的世界上做一批改动（邻居更新照样发生），写回测试世界。
fn edit<R>(g: &mut Game, f: impl FnOnce(&mut Edits) -> R) -> R {
    let (r, list) = {
        let mut e = Edits::new(&g.world, &mut g.lv);
        let r = f(&mut e);
        e.flush();
        (r, e.finish())
    };
    for (p, s) in list {
        g.world.set(p.into(), s);
    }
    r
}

/// 点 `face` 这一面，离底 `y` 格处。
fn point(p: IVec3, face: usize, y: f64) -> DVec3 {
    (p.as_dvec3() + 0.5 + vec(face).as_dvec3() * 0.5).with_y(p.y as f64 + y)
}

/// 主手拿着 `held` 右键 `p` 的顶面，打开了什么界面。只走方块自己的反应，不放方块。
/// `hotbar` 要给：是 None 时引擎当成副手，不调 `use_without_item`，永远开不了界面。
fn opened(g: &mut Game, p: IVec3, held: Option<sim::item::Stack>) -> Option<Menu> {
    let u = Use { pos: p, face: UP, point: point(p, UP, 1.0), inside: false, yaw: 0.0, pitch: 0.0, shift: false };
    let mut held = held;
    edit(g, |e| {
        #[rustfmt::skip]
        let mut hand = Hand {
            held: &mut held, creative: false, hungry: true, ate: None, eye: DVec3::new(0.5, 65.62, 0.5), give: Vec::new(), hotbar: Some([const { None }; 9]), seated: false,
            meal: None, bag: None, shift: false, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new(),
        };
        match e.use_block(&u, &mut hand) {
            Did::Open(m) => Some(m),
            _ => e.take_open(),
        }
    })
}

/// 在 [`AT`] 放一个炉子，三格里直接放好东西。
fn furnace(name: &str, input: &str, inputs: u8, coal: u8) -> (Game, RulesDir) {
    let (mut g, rules) = game();
    let s = state(name, &[]);
    assert_eq!(kind(s), Kind::Furnace, "{name} 就是引擎的熔炉（design.md D1）");
    g.world.set(AT, s);
    g.lv.restore(AT, Kind::Furnace, BlockEntity { items: vec![Some(stack(input, inputs)), Some(stack("coal", coal)), None], ..Default::default() });
    (g, rules)
}

/// 炉子三格里的 (名字, 个数)。
fn inside(g: &Game) -> [Option<(&'static str, u8)>; 3] {
    let be = &g.lv.entities[&AT];
    [0, 1, 2].map(|i| be.items[i].clone().map(|s| (s.name(), s.count)))
}

// ---------------- 九种工作方块 ----------------

// vanilla-extra-workstations / 九种工作方块 / 名字和状态
#[test]
fn names_and_states() {
    setup();
    let r = reg();
    // 名字、状态个数、默认状态（26.3 各个类的 registerDefaultState；织布机没写，取 facing 的第一个 north）
    #[rustfmt::skip]
    let table: [(&str, u32, &[(&str, &str)]); 9] = [
        ("smoker", 8, &[("facing", "north"), ("lit", "false")]),
        ("blast_furnace", 8, &[("facing", "north"), ("lit", "false")]),
        ("cartography_table", 1, &[]),
        ("fletching_table", 1, &[]),
        ("smithing_table", 1, &[]),
        ("loom", 4, &[("facing", "north")]),
        ("grindstone", 12, &[("face", "wall"), ("facing", "north")]),
        ("lectern", 16, &[("facing", "north"), ("has_book", "false"), ("powered", "false")]),
        ("brewing_stand", 8, &[("has_bottle_0", "false"), ("has_bottle_1", "false"), ("has_bottle_2", "false")]),
    ];
    for (name, count, default) in table {
        let full = format!("minecraft:{name}");
        let b = r.find(&full).unwrap_or_else(|| panic!("没有方块 {full}"));
        assert_eq!(b.ident.as_str(), full);
        assert_eq!(b.count as u32, count, "{name} 的状态个数");
        let s = r.default_of(&full).unwrap();
        let mut props: Vec<_> = b.props.iter().map(|p| (p.name, r.get(s, p.name).unwrap())).collect();
        props.sort();
        assert_eq!(props, default, "{name} 的默认状态");
        let item = r.item(&full).unwrap_or_else(|| panic!("没有物品 {full}"));
        assert_eq!(r.as_block(item).map(|b| b.name), Some(name), "{name} 的物品放下去就是它");
    }
}

// vanilla-extra-workstations / 九种工作方块 / 数值
#[test]
fn numbers() {
    setup();
    // 名字、硬度、抗爆（26.3 Blocks.java 的 strength：只写一个数的两样一样）
    #[rustfmt::skip]
    let table = [
        ("smoker", 3.5, 3.5), ("blast_furnace", 3.5, 3.5), ("grindstone", 2.0, 6.0), ("cartography_table", 2.5, 2.5), ("fletching_table", 2.5, 2.5),
        ("smithing_table", 2.5, 2.5), ("loom", 2.5, 2.5), ("lectern", 2.5, 2.5), ("brewing_stand", 0.5, 0.5),
    ];
    for (name, hardness, resistance) in table {
        let b = reg().block(state(name, &[]));
        assert_eq!((b.hardness, b.resistance), (hardness, resistance), "{name} 的硬度、抗爆");
        for s in b.base..b.base + b.count {
            let light = match name {
                "smoker" | "blast_furnace" if reg().is(s, "lit", "true") => 13,
                "brewing_stand" => 1,
                _ => 0,
            };
            assert_eq!(reg().state(s).light, light, "{} 的发光", world::name_of(s));
        }
    }
}

// ---------------- 放置和形状 ----------------

// vanilla-extra-workstations / 放置和形状 / 朝向
#[test]
fn placed_facing_the_player() {
    for name in ["smoker", "blast_furnace", "loom", "lectern"] {
        // 朝南、西、北、东看，放下去朝着玩家
        for (yaw, facing) in [(0.0, "north"), (90.0, "east"), (180.0, "south"), (270.0, "west")] {
            let (mut g, _rules) = game();
            g.player.y_rot = yaw;
            g.held = Some(stack(name, 1));
            g.right_click(AT - IVec3::Y, UP, point(AT - IVec3::Y, UP, 1.0));
            assert_eq!(reg().block(g.world.block(AT)).name, name, "放下了 {name}");
            assert_eq!(prop(&g, AT, "facing"), Some(facing), "{name}，偏航 {yaw}");
        }
    }
}

/// 朝南拿着砂轮右键，返回放在 `at` 的 (face, facing)。
fn place_grindstone(g: &mut Game, pitch: f32, on: IVec3, face: usize, at: IVec3) -> (&'static str, &'static str) {
    (g.player.y_rot, g.player.x_rot) = (0.0, pitch);
    g.held = Some(stack("grindstone", 1));
    g.right_click(on, face, on.as_dvec3() + 0.5 + vec(face).as_dvec3() * 0.5);
    assert_eq!(reg().block(g.world.block(at)).name, "grindstone", "俯仰 {pitch}：应放下了");
    (prop(g, at, "face").unwrap(), prop(g, at, "facing").unwrap())
}

// vanilla-extra-workstations / 放置和形状 / 砂轮的三种贴法
#[test]
fn grindstone_three_ways() {
    let p = IVec3::new(3, 66, 3);
    // 俯仰、点哪一面（贴着的方块在它的反方向）、应是什么
    let cases = [(80.0, UP, ("floor", "south")), (0.0, N, ("wall", "north")), (-80.0, DOWN, ("ceiling", "south"))];
    for (pitch, face, want) in cases {
        // 贴着石头放，再把石头拆掉
        let (mut g, _rules) = game();
        let on = p - vec(face);
        g.world.set(on, STONE);
        assert_eq!(place_grindstone(&mut g, pitch, on, face, p), want, "俯仰 {pitch}，贴着石头");
        let placed = g.world.block(p);
        assert!(g.dig(on));
        g.tick(3);
        assert_eq!(g.world.block(on), AIR, "前提：石头拆掉了");
        assert_eq!(g.world.block(p), placed, "俯仰 {pitch}：拆掉贴着的方块，砂轮还在");

        // 四周全是空气：点着能直接换掉的草放，这时只看朝哪看（BlockPlaceContext.getNearestLookingDirections）
        let (mut g, _rules) = game();
        g.world.set(p, block("short_grass"));
        assert_eq!(place_grindstone(&mut g, pitch, p, N, p), want, "俯仰 {pitch}，四周没有方块");
        g.tick(3);
        assert_eq!(reg().block(g.world.block(p)).name, "grindstone", "俯仰 {pitch}：没有贴着的也站得住");
    }

    // 点的面和看的方向对不上：先贴点到的那块（BlockPlaceContext.getNearestLookingDirections 把点到的面的反方向提到最前）
    for (pitch, face, want) in [(0.0, UP, ("floor", "south")), (0.0, DOWN, ("ceiling", "south")), (0.0, E, ("wall", "east")), (80.0, N, ("wall", "north"))] {
        let (mut g, _rules) = game();
        let on = p - vec(face);
        g.world.set(on, STONE);
        assert_eq!(place_grindstone(&mut g, pitch, on, face, p), want, "俯仰 {pitch}，点石头的 {} 面", world::blocks::DIR_NAMES[face]);
    }
}

/// 1/16 格的小方块 (x, y, z) 的中心在不在形状里。
fn filled(boxes: &[Box6], [x, y, z]: [i32; 3]) -> bool {
    let c = [x, y, z].map(|v| (v as f32 + 0.5) / 16.0);
    boxes.iter().any(|b| (0..3).all(|i| b[i] < c[i] && c[i] < b[i + 3]))
}

/// 一格里每个小方块（高到 24/16）都和 `want` 说的一样。
fn assert_shape(what: &str, boxes: &[Box6], want: impl Fn(i32, i32, i32) -> bool) {
    for y in 0..24 {
        for z in 0..16 {
            for x in 0..16 {
                assert_eq!(filled(boxes, [x, y, z]), want(x, y, z), "{what}：1/16 格 ({x}, {y}, {z})，形状 {boxes:?}");
            }
        }
    }
}

fn top(boxes: &[Box6]) -> f32 {
    boxes.iter().map(|b| b[4]).fold(0.0, f32::max) * 16.0
}

/// 居中的方柱（26.3 `Block.column`）：宽 `w`，高从 `y0` 到 `y1`。
fn column(w: i32, y0: i32, y1: i32) -> impl Fn(i32, i32, i32) -> bool {
    let side = 8 - w / 2..8 + w / 2;
    move |x, y, z| side.contains(&x) && side.contains(&z) && (y0..y1).contains(&y)
}

// vanilla-extra-workstations / 放置和形状 / 形状
#[test]
fn shapes() {
    // LecternBlock：底座 16 × 2，柱子 8 × 12；轮廓另加三级斜面，朝北时前面（z 小）低
    let s = state("lectern", &[("facing", "north")]);
    let (collision, outline) = (reg().collision(s), reg().outline(s));
    assert!((top(collision) - 14.0).abs() < 1e-3, "讲台碰撞最高 14/16，是 {}/16", top(collision));
    assert!((top(outline) - 18.0).abs() < 1e-3, "讲台轮廓最高 18/16，是 {}/16", top(outline));
    let (base, post) = (column(16, 0, 2), column(8, 2, 14));
    assert_shape("讲台碰撞", collision, |x, y, z| base(x, y, z) || post(x, y, z));
    for (z, high) in [(2, 14), (7, 16), (11, 18)] {
        assert!(filled(outline, [1, high - 1, z]) && !filled(outline, [1, high, z]), "讲台轮廓在 z = {z}/16 处高 {high}/16：{outline:?}");
    }

    // BrewingStandBlock：底座 14 × 2，杆子 2 × 12，碰撞和轮廓一样
    let s = state("brewing_stand", &[]);
    assert!((top(reg().collision(s)) - 14.0).abs() < 1e-3, "酿造台碰撞最高 14/16");
    let (base, rod) = (column(14, 0, 2), column(2, 2, 14));
    for (what, boxes) in [("酿造台碰撞", reg().collision(s)), ("酿造台轮廓", reg().outline(s))] {
        assert_shape(what, boxes, |x, y, z| base(x, y, z) || rod(x, y, z));
    }

    // GrindstoneBlock.makeShapes 朝北贴墙的一份：轮子，加左右两条腿
    let s = state("grindstone", &[("face", "wall"), ("facing", "north")]);
    for (what, boxes) in [("砂轮碰撞", reg().collision(s)), ("砂轮轮廓", reg().outline(s))] {
        assert_shape(what, boxes, |x, y, z| {
            let wheel = (4..12).contains(&x) && (2..14).contains(&y) && (0..12).contains(&z);
            let leg = (2..4).contains(&x) || (12..14).contains(&x);
            wheel || leg && ((6..10).contains(&y) && (7..16).contains(&z) || (5..11).contains(&y) && (3..9).contains(&z))
        });
    }
}

// ---------------- 挖掉 ----------------

// vanilla-extra-workstations / 挖掉和合成 / 用对工具挖得快
#[test]
fn right_tool_is_faster() {
    setup();
    for (tool, names) in [("iron_pickaxe", ["blast_furnace", "brewing_stand"]), ("iron_axe", ["loom", "lectern"])] {
        for name in names {
            let s = state(name, &[]);
            let (with, bare) = (mine_speed(Some(stack(tool, 1)), s), mine_speed(None, s));
            assert!(with > bare, "{tool} 挖 {name}：{with}，空手 {bare}");
        }
    }
}

// ---------------- 烟熏炉和高炉 ----------------

// vanilla-extra-workstations / 烟熏炉和高炉 / 快一倍
#[test]
fn twice_as_fast() {
    for (name, input, output) in [("smoker", "beef", "cooked_beef"), ("blast_furnace", "raw_iron", "iron_ingot")] {
        let (mut g, _rules) = furnace(name, input, 1, 1);
        g.tick(99);
        assert_eq!(inside(&g), [Some((input, 1)), None, None], "{name} 第 99 刻还没好");
        g.tick(1);
        assert_eq!(inside(&g), [None, None, Some((output, 1))], "{name} 第 100 刻出一个");
        assert_eq!(g.lv.entities[&AT].data[1], 800, "{name} 里一块煤的燃烧总时间");
        assert_eq!(prop(&g, AT, "lit"), Some("true"), "{name}");
        // 第 1 刻点着，烧满 800 刻，第 801 刻熄灭（AbstractFurnaceBlockEntity.serverTick）
        g.tick(700);
        assert_eq!(prop(&g, AT, "lit"), Some("true"), "{name} 第 800 刻还烧着");
        g.tick(1);
        assert_eq!(prop(&g, AT, "lit"), Some("false"), "{name} 第 801 刻熄灭");
    }
}

/// 重新放一个背面挨着 [`AT`] 的比较器，前面接一格红石粉，返回红石粉的 `power`（就是比较器的输出）。
fn comparator_reads(g: &mut Game) -> &'static str {
    let (comparator, wire) = (AT + vec(E), AT + vec(E) * 2);
    edit(g, |e| {
        e.set(comparator, AIR);
        e.set(wire, AIR);
        e.flush();
        // 比较器的 facing 朝着它读的那一格
        e.set(comparator, state("comparator", &[("facing", "west")]));
        e.flush();
        e.set(wire, block("redstone_wire"));
    });
    g.tick(4);
    prop(g, wire, "power").expect("前提：红石粉还在")
}

// vanilla-extra-workstations / 烟熏炉和高炉 / 比较器
#[test]
fn comparator_reads_the_slots() {
    for name in ["furnace", "smoker", "blast_furnace"] {
        let (mut g, _rules) = game();
        g.world.set(AT, state(name, &[]));
        g.lv.restore(AT, Kind::Furnace, BlockEntity { items: vec![None, Some(stack("coal", 64)), None], ..Default::default() });
        // 三格满了一格：floor(1/3 × 14) + 1（AbstractContainerMenu.getRedstoneSignalFromContainer）
        assert_eq!(comparator_reads(&mut g), "5", "{name} 里有 64 块煤");
        g.lv.entities.get_mut(&AT).expect("前提：炉子的内容还在").items[1] = None;
        assert_eq!(comparator_reads(&mut g), "0", "{name} 空了");
    }
}

// vanilla-extra-workstations / 烟熏炉和高炉 / 不收的不烧
#[test]
fn refuses_the_wrong_things() {
    for (name, input) in [("smoker", "raw_iron"), ("blast_furnace", "beef")] {
        let (mut g, _rules) = furnace(name, input, 1, 1);
        g.tick(200);
        assert_eq!(inside(&g), [Some((input, 1)), Some(("coal", 1)), None], "{name}");
        assert_eq!(prop(&g, AT, "lit"), Some("false"), "{name}");
    }
}

// vanilla-extra-workstations / 烟熏炉和高炉 / 右键开界面（标题在 client 的 `scenario_vanilla_extra`）
#[test]
fn right_click_opens_the_furnace_screen() {
    for name in ["smoker", "blast_furnace"] {
        let (mut g, _rules) = furnace(name, "beef", 1, 1);
        assert_eq!(opened(&mut g, AT, None), Some(Menu::Furnace(AT)), "{name}");
        assert_eq!(opened(&mut g, AT, Some(stack("stone", 1))), Some(Menu::Furnace(AT)), "手里拿着石头右键 {name}");
    }
}

// vanilla-extra-workstations / 烟熏炉和高炉 / 冒烟
#[test]
fn lit_ones_smoke() {
    let (mut g, _rules) = game();
    for (name, sound) in [("smoker", "block.smoker.smoke"), ("blast_furnace", "block.blastfurnace.fire_crackle")] {
        for facing in [N, S, E, W] {
            let s = state(name, &[("facing", world::blocks::DIR_NAMES[facing]), ("lit", "true")]);
            let b = sim::behavior::of_state(s).unwrap_or_else(|| panic!("{name} 有自己的方块行为"));
            // 是假的时客户端不调 animate_tick，改冒引擎熔炉的烟和火苗
            assert!(b.animates(), "{name} 自己冒烟");
            let mut random = || g.lv.float();
            let mut a = modapi::Animate::new(&mut random);
            for n in 1..=1000 {
                b.animate_tick(&mut a, s, AT);
                assert_eq!(a.particles.len(), n, "{name}：每次冒一缕");
            }
            for p in &a.particles {
                assert_eq!(p.particle.as_str(), "minecraft:smoke", "{name}：只有烟，没有火苗");
                let o = p.pos - AT.as_dvec3() - DVec3::new(0.5, 0.0, 0.5);
                if name == "smoker" {
                    assert!((o - DVec3::new(0.0, 1.1, 0.0)).length() < 1e-6, "烟熏炉的在正中上方 1.1 格：{o}");
                } else {
                    let f = vec(facing).as_dvec3();
                    let side = o - f * 0.52 - DVec3::Y * o.y;
                    assert!(side.dot(f).abs() < 1e-6 && side.length() < 0.3 + 1e-6, "高炉的在正面外 0.52 格，左右 0.3 格以内：{o}");
                    assert!((0.0..=9.0 / 16.0).contains(&o.y), "高炉的高 0 到 9/16：{o}");
                }
            }
            assert!(a.sounds.iter().all(|s| s.0.path() == sound), "{name}：{:?}", a.sounds.first());
            assert!((60..=140).contains(&a.sounds.len()), "{name}：一成的机会出声，响了 {} 次", a.sounds.len());

            // 灭着的
            let mut random = || g.lv.float();
            let mut a = modapi::Animate::new(&mut random);
            let off = reg().with(s, "lit", "false");
            (0..1000).for_each(|_| b.animate_tick(&mut a, off, AT));
            assert!(a.particles.is_empty() && a.sounds.is_empty(), "灭着的 {name} 没有动静");
        }
    }
}

// vanilla-extra-workstations / 烟熏炉和高炉 / 冒烟（声音换成了自己的：走刻时不再放熔炉的那种，design.md D1）
#[test]
fn no_furnace_crackle_while_burning() {
    for (name, input) in [("smoker", "beef"), ("blast_furnace", "raw_iron")] {
        let (mut g, _rules) = furnace(name, input, 64, 8);
        g.tick(4000);
        assert_eq!(prop(&g, AT, "lit"), Some("true"), "前提：{name} 一直烧着");
        // 熔炉平均 200 刻响一次
        assert!(g.sounds().iter().all(|s| s.0 != "block.furnace.fire_crackle"), "{name} 不放熔炉的声音");
    }
}

// ---------------- 讲台 ----------------

// vanilla-extra-workstations / 讲台的状态 / 空讲台
#[test]
fn empty_lectern_swallows_the_click() {
    let (mut g, _rules) = game();
    let s = state("lectern", &[]);
    g.world.set(AT, s);
    g.held = Some(stack("stone", 5));
    let above = AT + IVec3::Y;
    g.right_click(AT, UP, point(AT, UP, 1.0));
    assert_eq!((g.world.block(above), g.held.clone().map(|s| s.count)), (AIR, Some(5)), "没有放下石头");
    assert_eq!(g.world.block(AT), s, "讲台没变");
    assert_eq!(opened(&mut g, AT, Some(stack("stone", 5))), None, "拿着石头不开界面");
    assert_eq!(opened(&mut g, AT, None), None, "空手也不开界面");
    g.sneak(true);
    g.right_click(AT, UP, point(AT, UP, 1.0));
    assert_eq!((g.world.block(above), g.held.map(|s| s.count)), (STONE, Some(4)), "潜行着放下了");
}

// vanilla-extra-workstations / 讲台的状态 / 主手空着
#[test]
fn empty_hand_leaves_the_lectern_to_the_off_hand() {
    let (mut g, _rules) = game();
    g.world.set(AT, state("lectern", &[]));
    (g.held, g.offhand) = (None, Some(stack("stone", 5)));
    g.right_click(AT, UP, point(AT, UP, 1.0));
    assert_eq!((g.world.block(AT + IVec3::Y), g.offhand.map(|s| s.count)), (STONE, Some(4)));
}

// vanilla-extra-workstations / 讲台的状态 / 信号
#[test]
fn lectern_signal() {
    let (mut g, _rules) = game();
    let lectern = |on: &str| state("lectern", &[("powered", on)]);
    let up = AT + IVec3::Y;
    // 讲台在石头上：下面一圈的红石粉挨着石头（强信号），上面这个直接挨着讲台（弱信号）
    let below = [E, W, S, N].map(|d| AT + vec(d));
    let beside = up + vec(E) * 2;
    let near = up + vec(E);
    g.world.set(AT, STONE);
    g.world.set(up, lectern("true"));
    // 换讲台的状态以后，红石粉重新放一遍再读：这里量的是信号，不是翻页时怎么通知邻居
    let read = |g: &mut Game, on: &str| {
        edit(g, |e| {
            below.iter().for_each(|&p| e.set(p, AIR));
            e.set(up, lectern(on));
            e.flush();
            below.iter().for_each(|&p| e.set(p, block("redstone_wire")));
        });
        g.tick(2);
        below.map(|p| prop(g, p, "power").expect("红石粉还在"))
    };
    assert_eq!(read(&mut g, "true"), ["15"; 4]);
    assert_eq!(read(&mut g, "false"), ["0"; 4]);

    // 弱信号：贴着讲台侧面的红石粉有电，隔一格石头传不过去
    for (on, want) in [("true", "15"), ("false", "0")] {
        let (mut g, _rules) = game();
        g.world.set(up, lectern(on));
        g.world.set(near - IVec3::Y, STONE);
        edit(&mut g, |e| e.set(near, block("redstone_wire")));
        g.tick(2);
        assert_eq!(prop(&g, near, "power"), Some(want), "powered={on}，挨着讲台");
        let (mut g, _rules) = game();
        g.world.set(up, lectern(on));
        g.world.set(near, STONE);
        g.world.set(beside - IVec3::Y, STONE);
        edit(&mut g, |e| e.set(beside, block("redstone_wire")));
        g.tick(2);
        assert_eq!(prop(&g, beside, "power"), Some("0"), "powered={on}，侧面不是强信号");
    }
}

// vanilla-extra-workstations / 讲台的状态 / 比较器读空讲台
#[test]
fn comparator_reads_nothing_from_an_empty_lectern() {
    let (mut g, _rules) = game();
    g.world.set(AT, block("redstone_block"));
    assert_eq!(comparator_reads(&mut g), "15", "前提：比较器读得到背面那一格");
    for on in ["true", "false"] {
        g.world.set(AT, state("lectern", &[("powered", on)]));
        assert_eq!(comparator_reads(&mut g), "0", "没有书，powered={on}");
    }
}

// ---------------- 没有界面的工作方块 ----------------

// vanilla-extra-workstations / 没有界面的工作方块 / 右键
#[test]
fn right_click_without_a_screen() {
    for (name, places) in [("cartography_table", false), ("smithing_table", false), ("loom", false), ("grindstone", false), ("fletching_table", true)] {
        let (mut g, _rules) = game();
        let s = state(name, &[]);
        g.world.set(AT, s);
        g.held = Some(stack("stone", 5));
        g.right_click(AT, E, point(AT, E, 0.5));
        let want = if places { (STONE, Some(4)) } else { (AIR, Some(5)) };
        assert_eq!((g.world.block(AT + vec(E)), g.held.clone().map(|s| s.count)), want, "拿着石头右键 {name}");
        assert_eq!(g.world.block(AT), s, "{name} 没变");
        assert_eq!(opened(&mut g, AT, Some(stack("stone", 5))), None, "{name} 不开界面");
        assert_eq!(opened(&mut g, AT, None), None, "空手右键 {name} 不开界面");
    }
}

// vanilla-extra-brewing / 酿造台的菜单（需求正文：右键打开菜单；手里拿着方块也是，不放下去）
#[test]
fn right_click_opens_the_brewing_stand() {
    let (mut g, rules) = game();
    let s = state("brewing_stand", &[]);
    edit(&mut g, |e| e.set(AT, s));
    // 方块登记在整个进程那一份里，菜单的编号要按同样的模组次序数（`install_test_mods_with`）
    let all = Game::new(&[&modtest::TEST_A, &modtest::TEST_B, &vanilla_extra::MOD], rules.path()).expect("启动成功");
    let menu = Menu::Mod(AT, sim::menu::MenuTypes::of(&all.hooks).by_name("minecraft:brewing_stand").expect("酿造台有菜单"));
    for held in [Some(stack("stone", 5)), None] {
        assert_eq!(opened(&mut g, AT, held), Some(menu), "拿着 {held:?}");
    }
    g.held = Some(stack("stone", 5));
    g.right_click(AT, E, point(AT, E, 0.5));
    assert_eq!((g.world.block(AT + vec(E)), g.held.map(|s| s.count)), (AIR, Some(5)), "石头没有放下");
    assert_eq!(g.world.block(AT), s);
}

// ---------------- 敲钟 ----------------

thread_local! {
    /// 收到的 `BellRing`。
    static RINGS: RefCell<Vec<BellRing>> = const { RefCell::new(Vec::new()) };
}

static BELL_MOD: ModDef = ModDef { id: "rmc_test_bell", deps: &[], init: |r| r.on::<BellRing>(Prio::Normal, |e, _| RINGS.with(|s| s.borrow_mut().push(*e))) };

fn rings() -> Vec<BellRing> {
    RINGS.with(|s| std::mem::take(&mut *s.borrow_mut()))
}

/// 一听到钟响就把钟换成空气。
static WRECKER_MOD: ModDef = ModDef { id: "rmc_test_bell_wrecker", deps: &[], init: |r| r.on::<BellRing>(Prio::Normal, |e, ctx| ctx.cmd(Cmd::SetBlock(e.pos, AIR))) };

/// 一局，记下钟响。
fn bell_game() -> (Game, RulesDir) {
    bell_game_with(&[&BELL_MOD])
}

fn bell_game_with(mods: &[&ModDef]) -> (Game, RulesDir) {
    setup();
    rings();
    let rules = RulesDir::new();
    let g = Game::new(mods, rules.path()).expect("应通过启动检查");
    (g, rules)
}

// vanilla-extra-workstations / 敲钟 / 哪几面响
#[test]
fn which_sides_ring() {
    let (mut g, _rules) = bell_game();
    // facing=north：正反两面是南北
    for (attachment, sides) in [("floor", vec![S, N]), ("single_wall", vec![E, W]), ("double_wall", vec![E, W]), ("ceiling", vec![E, W, S, N])] {
        g.world.set(AT, state("bell", &[("attachment", attachment), ("facing", "north")]));
        // 离底多高：0.8124 以上不响；顶面、底面哪种都不响
        let hits = [E, W, S, N].into_iter().flat_map(|f| [(f, 0.5), (f, 0.81), (f, 0.82)]).chain([(UP, 1.0), (DOWN, 0.0)]);
        for (face, y) in hits {
            g.lv.events.clear();
            g.right_click(AT, face, point(AT, face, y));
            let what = format!("{attachment}，点 {} 面离底 {y}", world::blocks::DIR_NAMES[face]);
            let loud = sides.contains(&face) && y < 0.8124;
            assert_eq!(rings(), if loud { vec![BellRing { pos: AT, dir: face, by_player: true }] } else { vec![] }, "{what}：BellRing");
            assert_eq!(g.sounds().iter().filter(|s| s.0 == "block.bell.use").count(), loud as usize, "{what}：声音");
            assert_eq!(g.lv.events.iter().filter(|e| matches!(e, Event::Ring { .. })).count(), loud as usize, "{what}：钟在晃");
        }
    }
}

// vanilla-extra-workstations / 钟的墙 / 少一边、多一边
#[test]
fn bell_follows_its_walls() {
    let (mut g, _rules) = game();
    let (north, south) = (AT + vec(N), AT + vec(S));
    g.world.set(north, STONE);
    g.world.set(south, STONE);
    g.world.set(AT, state("bell", &[("attachment", "double_wall"), ("facing", "north")]));
    let steps = [
        (north, AIR, Some(("single_wall", "south"))),
        // 火把撑不住钟，还是单墙
        (north, block("torch"), Some(("single_wall", "south"))),
        (north, STONE, Some(("double_wall", "south"))),
        (south, AIR, Some(("single_wall", "north"))),
        (north, AIR, None),
    ];
    for (i, (p, to, want)) in steps.into_iter().enumerate() {
        edit(&mut g, |e| e.set(p, to));
        let got = (g.world.block(AT) != AIR).then(|| (prop(&g, AT, "attachment").unwrap(), prop(&g, AT, "facing").unwrap()));
        assert_eq!(got, want, "第 {} 步", i + 1);
    }
}

// vanilla-extra-workstations / 敲钟 / 红石敲
#[test]
fn redstone_rings_once() {
    let (mut g, _rules) = bell_game();
    g.world.set(AT, state("bell", &[("attachment", "floor"), ("facing", "north")]));
    let power = AT + vec(E);
    edit(&mut g, |e| e.set(power, block("redstone_block")));
    g.tick(2);
    assert_eq!(prop(&g, AT, "powered"), Some("true"), "前提：钟通了电");
    edit(&mut g, |e| e.set(power, AIR));
    g.tick(2);
    assert_eq!(prop(&g, AT, "powered"), Some("false"), "前提：钟断了电");
    let got = rings();
    assert_eq!(got.iter().map(|r| (r.pos, r.by_player)).collect::<Vec<_>>(), [(AT, false)], "放上响一次，拿掉不响");
}

// vanilla-extra-workstations / 敲钟 / 客户端预测
#[test]
fn prediction_does_not_tell_the_mods() {
    let (mut g, _rules) = bell_game();
    g.world.set(AT, state("bell", &[("attachment", "floor"), ("facing", "north")]));
    for client in [true, false] {
        g.lv.client_side = client;
        g.lv.events.clear();
        g.right_click(AT, N, point(AT, N, 0.5));
        assert_eq!(g.sounds().iter().filter(|s| s.0 == "block.bell.use").count(), 1, "客户端 {client}：声音");
        assert_eq!(g.lv.events.iter().filter(|e| matches!(e, Event::Ring { pos, dir } if (*pos, *dir) == (AT, N))).count(), 1, "客户端 {client}：钟在晃");
        // 服务端那一遍收得到，说明监听是好的
        let want = if client { vec![] } else { vec![BellRing { pos: AT, dir: N, by_player: true }] };
        assert_eq!(rings(), want, "客户端 {client}：BellRing");
    }
}

// vanilla-extra-workstations / 敲钟 / 听的把钟拆了
#[test]
fn a_listener_may_remove_the_bell() {
    let (mut g, _rules) = bell_game_with(&[&BELL_MOD, &WRECKER_MOD]);
    g.world.set(AT, state("bell", &[("attachment", "floor"), ("facing", "north")]));
    edit(&mut g, |e| e.set(AT + vec(E), block("redstone_block")));
    g.tick(2);
    assert_eq!(rings().iter().map(|r| (r.pos, r.by_player)).collect::<Vec<_>>(), [(AT, false)], "前提：红石敲响了一次");
    assert_eq!(g.world.block(AT), AIR, "钟没有被写回来");
}
