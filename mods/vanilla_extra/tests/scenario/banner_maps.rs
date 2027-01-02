//! 场景测试：地图上的旗帜（openspec 变更 vanilla-extra-banners，specs/vanilla-extra-banners/spec.md）。
//! 右键、挖、拿着地图走都经过 `game::Game`；坐标和标记的数照 26.3 `MapItemSavedData` 手算。

use crate::banners::{Flat, SPOT, at, game, save_edit_open, stack, tick, use_on};
use game::{Action, Game, PlayerAct, someone::Someone};
use glam::{DVec3, IVec3};
use modtest::sim;
use server::world::save::LevelData;
use sim::commands::Me;
use sim::item::{Name, Slot, Stack};
use sim::map::{Map, MapBanner, Mark, MarkKind};
use sim::player::GameMode;
use std::path::Path;
use vanilla_extra::banner::COLORS;
use world::{AIR, STONE, reg};

/// 叫 `name` 的 `color` 色旗帜；空的是没起名。
fn named(color: &str, name: &str) -> Stack {
    Stack { title: Name::new(name), ..stack(&format!("{color}_banner"), 1) }
}

/// 新建一张中心在 (x, z) 那一片的地图，返回编号。
fn new_map(g: &mut Game, x: f64, z: f64, scale: u8) -> u32 {
    g.lv.add_map(Map::new(x, z, scale))
}

fn held(tag: u32) -> Slot {
    Some(Stack { tag, ..stack("filled_map", 1) })
}

/// 站到 `pos` 跟前，够得着。
fn go(g: &mut Game, pos: IVec3) {
    g.player.pos = DVec3::new(pos.x as f64 + 0.5, 64.0, pos.z as f64 - 2.5);
}

/// 走过去把旗立在 `pos` 的地上。
fn stand(g: &mut Game, w: &mut Flat, pos: IVec3, banner: Stack) {
    go(g, pos);
    g.inv.items[0] = Some(banner.clone());
    use_on(g, w, pos - IVec3::Y, IVec3::Y);
    assert_eq!(reg().block(at(w, pos)).name, banner.name(), "前提：旗立在 {pos}");
}

/// 走过去，主手拿着地图右键 `pos` 的旗帜，再走一刻。
fn click(g: &mut Game, w: &mut Flat, map: u32, pos: IVec3) {
    go(g, pos);
    g.inv.items[0] = held(map);
    use_on(g, w, pos, -IVec3::Z);
    tick(g, w);
}

fn marks(g: &Game, map: u32) -> &[MapBanner] {
    &g.lv.map(map).expect("应有这张图").banners
}

/// 走一刻，顺着 x 来回挪一点。
fn stroll(g: &mut Game, w: &mut Flat, n: u32) {
    g.player.pos.x += if n / 8 % 2 == 0 { 0.2 } else { -0.2 };
    tick(g, w);
}

// vanilla-extra-banners / 地图上的旗帜 / 加上再去掉
#[test]
fn clicking_twice_adds_and_removes() {
    let (mut g, mut w) = game(GameMode::Survival);
    let map = new_map(&mut g, 0.5, 0.5, 0);
    assert_eq!(g.lv.map(map).unwrap().center, [0, 0], "前提：图的中心");
    stand(&mut g, &mut w, SPOT, named("red", "家"));

    click(&mut g, &mut w, map, SPOT);
    let [b] = marks(&g, map).clone() else { panic!("应正好一个标记：{:?}", marks(&g, map)) };
    assert_eq!((b.pos, COLORS[b.color as usize], b.name.as_str()), (SPOT, "red", "家"));
    // 旗在 (0.5, 3.5)，一个像素是标记的两格：0.5×2+0.5 截成 1，3.5×2+0.5 截成 7；180 度是 8 个 1/16 圈
    let (mark, name) = g.lv.map(map).unwrap().banner_mark(&b).expect("在图里，应有标记");
    assert_eq!(mark, Mark { kind: MarkKind::RedBanner, x: 1, y: 7, rot: 8 });
    assert_eq!(name.as_str(), "家");

    click(&mut g, &mut w, map, SPOT);
    assert_eq!(marks(&g, map), []);
    assert_eq!(reg().block(at(&w, SPOT)).name, "red_banner", "旗还立着");
    assert_eq!(g.inv.items[0], held(map), "地图还在手里");
}

// vanilla-extra-maps / 探险地图的物品：需求里的"和已填地图一样"：右键旗帜（26.3 `MapItem.useOn`，16 种都是 `MapItem`）
#[test]
fn explorer_maps_mark_banners_too() {
    let (mut g, mut w) = game(GameMode::Survival);
    let map = new_map(&mut g, 0.5, 0.5, 0);
    stand(&mut g, &mut w, SPOT, named("red", "家"));
    let item = Some(Stack { tag: map, ..stack("plains_village_map", 1) });
    for want in [1, 0] {
        go(&mut g, SPOT);
        g.inv.items[0] = item;
        use_on(&mut g, &mut w, SPOT, -IVec3::Z);
        tick(&mut g, &mut w);
        assert_eq!(marks(&g, map).len(), want, "点一下加上，再点一下去掉");
    }
    assert_eq!(g.inv.items[0], item, "地图还在手里");
}

// vanilla-extra-banners / 地图上的旗帜 / 加上再去掉
// 需求里的"同色"：16 种颜色，立着的和贴墙的；没起名的标记没有名字
#[test]
fn marks_have_the_banner_color() {
    let (mut g, mut w) = game(GameMode::Survival);
    let map = new_map(&mut g, 0.5, 0.5, 0);
    for (i, color) in COLORS.iter().enumerate() {
        let floor = IVec3::new(i as i32 * 2 - 16, 64, 3);
        stand(&mut g, &mut w, floor, named(color, ""));
        // 贴墙的在 10 格外，背后垫一块石头
        let wall = floor + IVec3::Z * 10;
        w.0.insert((wall + IVec3::Z).to_array(), STONE);
        go(&mut g, wall);
        g.inv.items[0] = Some(named(color, ""));
        use_on(&mut g, &mut w, wall + IVec3::Z, -IVec3::Z);
        assert_eq!(reg().block(at(&w, wall)).name, format!("{color}_wall_banner"), "前提：贴在墙上");

        for pos in [floor, wall] {
            click(&mut g, &mut w, map, pos);
            let b = marks(&g, map).iter().find(|b| b.pos == pos).unwrap_or_else(|| panic!("{color} 的旗在 {pos}，应有标记")).clone();
            assert_eq!((b.color as usize, b.name.as_str()), (i, ""), "{color}");
            let (mark, name) = g.lv.map(map).unwrap().banner_mark(&b).expect("在图里");
            assert_eq!((mark.kind, name.as_str()), (MarkKind::BANNERS[i], ""), "{color}");
        }
    }
    assert_eq!(marks(&g, map).len(), 32);
}

// vanilla-extra-banners / 地图上的旗帜 / 旗帜没了
#[test]
fn mark_goes_when_the_spot_is_redrawn() {
    let (mut g, mut w) = game(GameMode::Survival);
    let map = new_map(&mut g, 0.5, 0.5, 0);
    let other = SPOT + IVec3::X * 4;
    stand(&mut g, &mut w, SPOT, named("red", "家"));
    stand(&mut g, &mut w, other, named("blue", "井"));
    click(&mut g, &mut w, map, other);
    click(&mut g, &mut w, map, SPOT);
    let has = |g: &Game, pos| marks(g, map).iter().any(|b| b.pos == pos);
    assert!(has(&g, SPOT) && has(&g, other), "前提：两个标记");

    // 地图收进背包，换斧头挖（空手要多走二十几刻），这时候图不重画
    g.inv.items[0] = Some(stack("diamond_axe", 1));
    g.inv.items[9] = held(map);
    g.act(Action::PlayerAction { action: PlayerAct::StartDestroyBlock, pos: SPOT, direction: IVec3::Y }, &mut w);
    let mut n = 0;
    while at(&w, SPOT) != AIR {
        tick(&mut g, &mut w);
        n += 1;
        assert!(n < 200, "挖了 200 刻还没挖掉");
    }
    // 每刻画十六分之一，16 刻是一整轮
    for n in 0..16 {
        stroll(&mut g, &mut w, n);
    }
    assert!(has(&g, SPOT), "没拿着地图，那一格没有重画，标记还在");

    // 拿在手里走；每刻画十六分之一，32 刻里一定画到
    g.inv.items[9] = None;
    g.inv.items[0] = held(map);
    let mut n = 0;
    while has(&g, SPOT) {
        stroll(&mut g, &mut w, n);
        n += 1;
        assert!(n <= 32, "拿着地图走了 32 刻，标记还在");
    }
    // 再走一整轮，还立着的那面不能跟着没了
    for n in 0..16 {
        stroll(&mut g, &mut w, n);
    }
    let left: Vec<_> = marks(&g, map).iter().map(|b| (b.pos, COLORS[b.color as usize], b.name.as_str())).collect();
    assert_eq!(left, [(other, "blue", "井")]);
}

// vanilla-extra-banners / 地图上的旗帜 / 旗帜没了：两个人拿着同一张图，一个在很远的地方
#[test]
fn mark_goes_while_someone_far_away_holds_a_copy() {
    let (mut g, mut w) = game(GameMode::Creative);
    let map = new_map(&mut g, 0.5, 0.5, 0);
    // 挨着的两列，一单一双
    let spots = [SPOT, SPOT + IVec3::X];
    for (pos, color) in spots.into_iter().zip(["red", "blue"]) {
        stand(&mut g, &mut w, pos, named(color, ""));
        click(&mut g, &mut w, map, pos);
    }
    assert_eq!(marks(&g, map).len(), 2, "前提：两个标记");
    let mut far = Someone::new(Me::new("乙", 2), GameMode::Survival);
    far.player.pos = DVec3::new(5000.5, 64.0, 0.5);
    (far.player.on_ground, far.spawned) = (true, true);
    far.inv.items[0] = held(map);
    g.join(far);

    go(&mut g, SPOT);
    for pos in spots {
        g.act(Action::PlayerAction { action: PlayerAct::StartDestroyBlock, pos, direction: IVec3::Y }, &mut w);
        assert_eq!(at(&w, pos), AIR, "前提：创造模式一下就掉");
    }
    for n in 0..16 {
        stroll(&mut g, &mut w, n);
    }
    assert_eq!(marks(&g, map), [], "每个拿着图的人 16 刻都画完一整轮");
}

// vanilla-extra-banners / 地图上的旗帜 / 旗帜没了：世界冻结着（`tick freeze`），或者加速到每刻多走一刻世界（`tick rate 40`）
#[test]
fn mark_goes_whatever_the_world_tick_does() {
    for frozen in [true, false] {
        let (mut g, mut w) = game(GameMode::Creative);
        let map = new_map(&mut g, 0.5, 0.5, 0);
        // 挨着的两列，一单一双
        let spots = [SPOT, SPOT + IVec3::X];
        for (pos, color) in spots.into_iter().zip(["red", "blue"]) {
            stand(&mut g, &mut w, pos, named(color, ""));
            click(&mut g, &mut w, map, pos);
        }
        assert_eq!(marks(&g, map).len(), 2, "前提：两个标记");
        for pos in spots {
            w.0.insert(pos.to_array(), AIR);
        }
        g.lv.tick.set_frozen(frozen);
        for _ in 0..16 {
            let was = g.lv.time;
            g.tick_all(&mut w, &mut [] as &mut [(u32, game::NoHost)]);
            if !frozen {
                g.world_only_tick(&mut w);
            }
            assert_eq!(g.lv.time - was, if frozen { 0 } else { 2 }, "前提：世界走了几刻");
        }
        assert_eq!(marks(&g, map), [], "16 刻画完一整轮，冻结 {frozen}");
    }
}

// vanilla-extra-banners / 地图上的旗帜 / 图外的
#[test]
fn banners_past_63_pixels_are_ignored() {
    // (比例, 中心, [(旗的坐标, 在图里时标记的坐标)])。旗按格子正中算：
    // 1:1 的 62 → 62.5 像素，63 → 63.5；1:2 的 189 → (189.5-64)/2 = 62.75，190 → 63.25，负的那边一样
    let cases = [
        (0, 0, [(62, Some(125)), (63, None), (-63, Some(-124)), (-64, None)]),
        (1, 64, [(189, Some(126)), (190, None), (-62, Some(-125)), (-63, None)]),
    ];
    for (scale, center, spots) in cases {
        let (mut g, mut w) = game(GameMode::Survival);
        let map = new_map(&mut g, 0.5, 0.5, scale);
        let m = g.lv.map(map).unwrap();
        assert_eq!((m.center, m.scale), ([center; 2], scale), "前提：图的中心和比例");
        for (v, want) in spots {
            // 两个方向各试一次，另一个方向在中心
            for along_x in [true, false] {
                let pos = if along_x { IVec3::new(v, 64, center) } else { IVec3::new(center, 64, v) };
                stand(&mut g, &mut w, pos, named("red", "家"));
                click(&mut g, &mut w, map, pos);
                let Some(want) = want else {
                    assert_eq!(marks(&g, map), [], "1:{} 的图，{pos} 在外面", 1 << scale);
                    continue;
                };
                let [b] = marks(&g, map).clone() else { panic!("1:{} 的图，{pos} 在里面，应有一个标记", 1 << scale) };
                assert_eq!(b.pos, pos);
                let (mark, _) = g.lv.map(map).unwrap().banner_mark(&b).expect("在图里");
                assert_eq!(if along_x { mark.x } else { mark.y }, want, "1:{} 的图，{pos}", 1 << scale);
                // 去掉，下一处从空的开始
                click(&mut g, &mut w, map, pos);
                assert_eq!(marks(&g, map), []);
            }
        }
    }
}

/// 图上有两个标记的一局：叫"家"的红旗，没起名的蓝旗。
fn marked() -> (Game, Flat, u32) {
    let (mut g, mut w) = game(GameMode::Survival);
    let map = new_map(&mut g, 0.5, 0.5, 1);
    for (pos, banner) in [(SPOT, named("red", "家")), (SPOT + IVec3::X * 4, named("blue", ""))] {
        stand(&mut g, &mut w, pos, banner);
        click(&mut g, &mut w, map, pos);
    }
    assert_eq!(marks(&g, map).len(), 2, "前提：两个标记");
    (g, w, map)
}

// vanilla-extra-banners / 地图上的旗帜 / 需求正文"标记 SHALL 随存档"
#[test]
fn marks_survive_saving() {
    let (g, w, map) = marked();
    let (lv, _) = save_edit_open(LevelData::capture(&g.lv, None), &w.0, |_| ());
    let m = lv.map(map).expect("图应存着");
    let mut got: Vec<_> = m.banners.iter().map(|b| (b.pos.x, b.pos, COLORS[b.color as usize], b.name.as_str())).collect();
    got.sort_by_key(|b| b.0);
    let blue = SPOT + IVec3::X * 4;
    assert_eq!(got, [(0, SPOT, "red", "家"), (4, blue, "blue", "")]);
    let red = m.banners.iter().find(|b| b.pos == SPOT).unwrap();
    assert_eq!(m.banner_mark(red).map(|(k, name)| (k.kind, name)), Some((MarkKind::RedBanner, Name::new("家"))));
}

/// 改成旧存档的样子：地图没有 `banners` 这一项。备份也删掉，免得读到它。
fn drop_banners_field(dir: &Path) {
    let p = dir.join("world.json");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).expect("应有 world.json")).expect("应是 JSON");
    let maps = v["shared"]["maps"].as_array_mut().expect("应存着地图");
    assert_eq!(maps.len(), 1, "前提：一张图");
    let old = maps[0].as_object_mut().expect("地图是一个对象").remove("banners");
    assert!(old.is_some(), "前提：新存档里有 banners");
    std::fs::write(&p, v.to_string()).expect("写得成");
    let _ = std::fs::remove_file(dir.join("world.json.bak"));
}

// vanilla-extra-banners / 地图上的旗帜 / 需求正文"标记 SHALL 随存档"：没有这一项的旧存档
#[test]
fn old_maps_load_without_marks() {
    let (g, w, map) = marked();
    let (lv, _) = save_edit_open(LevelData::capture(&g.lv, None), &w.0, drop_banners_field);
    let (was, now) = (g.lv.map(map).unwrap(), lv.map(map).expect("图应读得到"));
    assert_eq!(now.banners, []);
    assert!(was.pixels.iter().any(|&p| p != 0), "前提：图画过");
    assert!((now.center, now.scale) == (was.center, was.scale) && now.pixels == was.pixels, "图的别的内容不变");
}
