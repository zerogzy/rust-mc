//! 场景测试：制图台界面的样子（openspec 变更 vanilla-extra-cartography，specs/vanilla-extra-cartography/spec.md）。
//! 给登记的界面看一张假的地图，记下它画了什么。位置、大小和先后照 26.3 `CartographyTableScreen`，都相对界面左上角。

use crate::banners::stack;
use modapi::client::menu::{BlockMenuView, MenuPart, MenuScreens};
use modapi::client::{MapData, MapDecoration};
use modtest::client::{DrawKind, Recorded};
use modtest::sim;
use sim::item::{Slot, Stack};
use sim::menu::MenuTypes;
use std::sync::Arc;

const LEFT: i32 = 125;
const TOP: i32 = 37;
/// 地图的编号，和它的画面的 `version`。
const ID: u32 = 7;
const VERSION: u32 = 41;

struct Fake {
    scale: u8,
    locked: bool,
}

impl MapData for Fake {
    fn pixels(&self) -> &[u8] {
        &[34; 128 * 128]
    }
    fn version(&self) -> u32 {
        VERSION
    }
    fn scale(&self) -> u8 {
        self.scale
    }
    fn locked(&self) -> bool {
        self.locked
    }
    fn decorations(&self) -> Vec<MapDecoration> {
        Vec::new()
    }
}

/// 地图格里是 `map`、材料格里是 `additional` 时画的一帧。
fn frame(map: Option<Fake>, additional: Slot) -> Recorded {
    let (g, _rules) = crate::vanilla_extra::game();
    let key = MenuTypes::of(&g.hooks).by_name("minecraft:cartography_table").expect("应登记了制图台的菜单");
    let painter = MenuScreens::get(&g.hooks, key).and_then(|s| s.painter.clone()).expect("制图台应登记了自己画的界面");
    assert_eq!(painter.open(), Some((176, 166)), "界面的宽高");
    let item = map.is_some().then(|| Stack { tag: ID, ..stack("filled_map", 1) });
    let data = map.map(|m| Arc::new(m) as Arc<dyn MapData>);
    let view = BlockMenuView { pos: glam::IVec3::ZERO, extra: &[], inputs: &[item, additional], maps: &[data, None], result: None, left: LEFT, top: TOP };
    painter.see_block(&view, &[const { None }; 36]);
    let mut rec = Recorded::new(427, 240);
    painter.draw(&mut rec, MenuPart::Below { mouse: (0, 0), partial: 0.0 });
    painter.draw(&mut rec, MenuPart::Above);
    painter.close();
    rec
}

/// 画的一样东西：精灵的短名（地图的画面是 `PICTURE`），相对界面左上角的 x、y，宽，高。
type Piece = (&'static str, i32, i32, f32, f32);
const PICTURE: &str = "画面";

/// 按先后画的精灵和地图画面，要正好是 `want`。
#[track_caller]
fn assert_pieces(rec: &Recorded, want: &[Piece], what: &str) {
    let mut got = Vec::new();
    for d in &rec.calls {
        let (x, y) = (d.x - LEFT, d.y - TOP);
        match d.kind {
            DrawKind::Sprite => {
                let name = d.name.strip_prefix("minecraft:").unwrap_or(&d.name);
                let name = name.strip_prefix("container/cartography_table/").unwrap_or(name);
                got.push((name.to_owned(), x, y, d.w as f32, d.h as f32));
            }
            DrawKind::Map => {
                assert_eq!((d.name.as_str(), d.color), ("7", VERSION), "{what}：画的应是那张地图");
                got.push((PICTURE.to_owned(), x, y, d.u, d.u));
            }
            _ => {}
        }
    }
    // 边长是 128 乘 0.226、0.34、0.45，只差浮点的零头
    let same = |g: &(String, i32, i32, f32, f32), w: &Piece| (g.0.as_str(), g.1, g.2) == (w.0, w.1, w.2) && (g.3 - w.3).abs() < 0.01 && (g.4 - w.4).abs() < 0.01;
    assert!(got.len() == want.len() && got.iter().zip(want).all(|(g, w)| same(g, w)), "{what}：画了 {got:?}，应是 {want:?}");
}

const ERROR: Piece = ("error", 35, 31, 28.0, 21.0);
const PLAIN: [Piece; 2] = [("map", 67, 13, 66.0, 66.0), (PICTURE, 71, 17, 57.6, 57.6)];
const ZOOMED: [Piece; 2] = [("scaled_map", 67, 13, 66.0, 66.0), (PICTURE, 85, 31, 28.928, 28.928)];
const COPIES: [Piece; 4] = [
    ("duplicated_map", 83, 13, 50.0, 66.0),
    (PICTURE, 86, 16, 43.52, 43.52),
    ("duplicated_map", 67, 29, 50.0, 66.0),
    (PICTURE, 70, 32, 43.52, 43.52),
];
const LOCK: Piece = ("locked", 118, 60, 10.0, 14.0);

fn one(name: &str) -> Slot {
    Some(stack(name, 1))
}

// vanilla-extra-cartography / 制图台界面的样子 / 四种样子
#[test]
fn four_looks() {
    let map = || Some(Fake { scale: 0, locked: false });
    assert_pieces(&frame(map(), None), &PLAIN, "只有地图");
    assert_pieces(&frame(map(), one("paper")), &ZOOMED, "加纸");
    assert_pieces(&frame(map(), one("map")), &COPIES, "加空地图");
    assert_pieces(&frame(map(), one("glass_pane")), &[PLAIN[0], PLAIN[1], LOCK], "加玻璃板");
}

// vanilla-extra-cartography / 制图台界面的样子 / 画叉
#[test]
fn error_cross() {
    let locked = || Some(Fake { scale: 0, locked: true });
    // 画了叉，中间照原样画
    assert_pieces(&frame(locked(), one("paper")), &[ERROR, PLAIN[0], PLAIN[1]], "锁住的加纸");
    assert_pieces(&frame(locked(), one("glass_pane")), &[ERROR, PLAIN[0], PLAIN[1], LOCK], "锁住的加玻璃板");
    assert_pieces(&frame(locked(), one("map")), &COPIES, "锁住的加空地图");
    // 需求里的"到头的加纸"；第 3 级的还能放大
    let level = |scale| Some(Fake { scale, locked: false });
    assert_pieces(&frame(level(4), one("paper")), &[ERROR, PLAIN[0], PLAIN[1]], "第 4 级加纸");
    assert_pieces(&frame(level(3), one("paper")), &ZOOMED, "第 3 级加纸");
}

// vanilla-extra-cartography / 制图台界面的样子：需求里的背景、标题的位置，标题往上 2
#[test]
fn background_and_labels() {
    let rec = frame(Some(Fake { scale: 0, locked: false }), None);
    let back = &rec.calls[0];
    assert_eq!((back.kind, back.name.as_str()), (DrawKind::Blit, "minecraft:textures/gui/container/cartography_table.png"), "最先画背景");
    assert_eq!((back.x, back.y, back.u, back.v, back.w, back.h, back.tex_w, back.tex_h), (LEFT, TOP, 0.0, 0.0, 176, 166, 256, 256));
    let texts: Vec<_> = rec.calls.iter().filter(|d| d.kind == DrawKind::Text).map(|d| (d.name.as_str(), d.x - LEFT, d.y - TOP, d.color, d.shadow)).collect();
    assert_eq!(texts, [("container.cartography_table", 8, 4, 0xFF40_4040, false), ("container.inventory", 8, 72, 0xFF40_4040, false)]);
}
