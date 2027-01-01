//! 场景测试：织布机的界面（openspec 变更 vanilla-extra-loom，specs/vanilla-extra-loom/spec.md）「画面」「滚动」。
//! 给登记的界面看几格原料，记下它画了什么；滚轮和拖动从客户端的事件总线发，次序和 `client` 的 `screens.rs` 一样。
//! 位置、大小照 26.3 `LoomScreen`，都相对界面左上角。
//!
//! 小旗要把贴图的 21×40 缩成 5×10，`modtest::client::Recorded` 的贴图调用不算变换，所以这里自己记（[`Canvas`]）：
//! 记的都是变换以后的位置和大小。

use crate::banners::stack;
use crate::loom::{banner, circle, short, woven};
use crate::vanilla_extra::game;
use modapi::client::event::{ClientBus, MouseDraggedPre, MousePressedPre, MouseReleasedPre, ScreenDrag, ScreenInfo, ScreenMouse};
use modapi::client::GuiGraphics;
use modapi::client::menu::{BlockMenuView, MenuClick, MenuPainter, MenuPart, MenuScreens};
use modtest::sim;
use modtest::{Game, RulesDir};
use sim::item::Slot;
use sim::menu::MenuTypes;
use std::collections::BTreeSet;
use std::sync::Arc;
use vanilla_extra::banner::{Layer, Pattern, layers, set_layers};
use vanilla_extra::loom::{NO_ITEM_REQUIRED, selectable};

const LEFT: i32 = 125;
const TOP: i32 = 37;
const SCREEN: ScreenInfo<'static> = ScreenInfo { id: "minecraft:container", width: 427, height: 240 };
/// 鼠标在界面外面。
const AWAY: (i32, i32) = (-100, -30);

/// 26.3 `DyeColor` 的 `textureDiffuseColor`，不透明。
const WHITE: u32 = 0xFF00_0000 | 16_383_998;
const GRAY: u32 = 0xFF00_0000 | 4_673_362;
const RED: u32 = 0xFF00_0000 | 11_546_150;
const BLUE: u32 = 0xFF00_0000 | 3_949_738;
const PLAIN: u32 = 0xFFFF_FFFF;

// ---------------- 记下画了什么 ----------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    Blit,
    Sprite,
    Fill,
    Text,
}

/// 画的一样东西。
#[derive(Clone, Debug)]
struct Piece {
    what: What,
    /// 贴图、精灵的名字（不带 `minecraft:`）或者字；色块是空的。
    name: String,
    /// 相对界面左上角：x、y、宽、高，变换以后的。
    at: [f32; 4],
    /// 贴图里取哪一块：u、v、宽、高，和贴图总宽、总高。
    uv: [f32; 6],
    color: u32,
}

impl Piece {
    fn is_at(&self, x: i32, y: i32, w: i32, h: i32) -> bool {
        near(&self.at, &[x, y, w, h].map(|v| v as f32))
    }
}

fn near(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01)
}

#[derive(Default)]
struct Canvas {
    pieces: Vec<Piece>,
    /// 提示框的一行：字，鼠标的位置。
    tips: Vec<(String, i32, i32)>,
    /// 现在的变换（挪 x、挪 y、放大 x、放大 y）和记下的。
    pose: Option<[f32; 4]>,
    poses: Vec<[f32; 4]>,
}

impl Canvas {
    fn now(&self) -> [f32; 4] {
        self.pose.unwrap_or([0.0, 0.0, 1.0, 1.0])
    }

    fn push(&mut self, what: What, name: &str, [x, y, w, h]: [i32; 4], uv: [f32; 6], color: u32) {
        let [px, py, kx, ky] = self.now();
        let at = [px + x as f32 * kx - LEFT as f32, py + y as f32 * ky - TOP as f32, w as f32 * kx, h as f32 * ky];
        self.pieces.push(Piece { what, name: short(name).to_owned(), at, uv, color });
    }

    fn of(&self, what: What) -> impl Iterator<Item = &Piece> {
        self.pieces.iter().filter(move |p| p.what == what)
    }

    /// 画的精灵，按先后：名字去掉 `container/`，x、y、宽、高。
    fn sprites(&self) -> Vec<(&str, [i32; 4])> {
        self.of(What::Sprite).map(|p| (p.name.strip_prefix("container/").unwrap_or(&p.name), p.at.map(|v| v.round() as i32))).collect()
    }

    /// 除了图案按钮以外的精灵，按先后。
    fn others(&self) -> Vec<(&str, [i32; 4])> {
        self.sprites().into_iter().filter(|s| !s.0.starts_with("loom/pattern")).collect()
    }

    /// 图案按钮，按位置（先行后列）：哪种底图、x、y。每个都是 14×14。
    fn buttons(&self) -> Vec<(&str, i32, i32)> {
        let mut v = Vec::new();
        for (name, [x, y, w, h]) in self.sprites() {
            if let Some(kind) = name.strip_prefix("loom/") && kind.starts_with("pattern") {
                assert_eq!((w, h), (14, 14), "{name} 的大小");
                v.push((kind, x, y));
            }
        }
        v.sort_by_key(|b| (b.2, b.1));
        v
    }

    /// 按钮上的图案，按位置：名字。每个按钮先画底图，再画灰底，再画图案。
    #[track_caller]
    fn patterns(&self) -> Vec<&str> {
        let find = |what: What, x: i32, y: i32| {
            let mut all = self.pieces.iter().enumerate().filter(|(_, p)| p.what == what && p.is_at(x + 4, y + 2, 5, 10));
            let one = all.next().unwrap_or_else(|| panic!("({x}, {y}) 的按钮上没有 {what:?}：{:#?}", self.pieces));
            assert!(all.next().is_none(), "({x}, {y}) 的按钮上有两份 {what:?}");
            one
        };
        let buttons = self.buttons();
        let names: Vec<&str> = buttons
            .iter()
            .map(|&(_, x, y)| {
                let back = self.pieces.iter().position(|p| p.what == What::Sprite && p.is_at(x, y, 14, 14)).expect("刚找到过");
                let (cloth, fill) = find(What::Fill, x, y);
                let (print, blit) = find(What::Blit, x, y);
                assert!(back < cloth && cloth < print, "({x}, {y}) 的先后：{back}、{cloth}、{print}");
                assert_eq!((fill.color, blit.color), (GRAY, PLAIN), "({x}, {y}) 的灰底和图案");
                assert!(near(&blit.uv, &[0.0, 1.0, 21.0, 40.0, 64.0, 64.0]), "({x}, {y}) 取贴图的哪一块：{:?}", blit.uv);
                texture(&blit.name)
            })
            .collect();
        assert_eq!(self.of(What::Fill).count(), names.len(), "没有别的色块");
        names
    }

    /// 预览里的几层，从下到上：贴图名、颜色。最下面的旗布 `banner_base` 全被盖住了，画不画都行，要画只能在最下面。
    #[track_caller]
    fn preview(&self) -> Vec<(&str, u32)> {
        let mut v = Vec::new();
        for (i, p) in self.of(What::Blit).filter(|p| p.is_at(141, 8, 20, 40)).enumerate() {
            assert!(near(&p.uv, &[1.0, 1.0, 20.0, 40.0, 64.0, 64.0]), "{} 取贴图的哪一块：{:?}", p.name, p.uv);
            match texture(&p.name) {
                "banner_base" => assert_eq!(i, 0, "旗布要在最下面"),
                n => v.push((n, p.color)),
            }
        }
        // 右边那一块里不应有别的贴图
        let near_by = self.of(What::Blit).filter(|p| p.at[0] >= 135.0 && p.at[1] < 57.0).count();
        let whole = self.of(What::Blit).filter(|p| p.is_at(141, 8, 20, 40)).count();
        assert_eq!(near_by, whole, "预览应正好在 (141, 8)，20×40：{:#?}", self.pieces);
        v
    }

    /// 滚动条：亮不亮，y。
    #[track_caller]
    fn scroller(&self) -> (bool, i32) {
        let all: Vec<_> = self.sprites().into_iter().filter(|s| s.0.starts_with("loom/scroller")).collect();
        let [(name, [x, y, w, h])] = all[..] else { panic!("应正好一个滚动条：{all:?}") };
        assert_eq!((x, w, h), (119, 12, 15), "滚动条的位置和大小");
        (name == "loom/scroller", y)
    }

    fn has_error(&self) -> bool {
        self.sprites().iter().any(|s| s.0 == "loom/error")
    }
}

/// `textures/entity/banner/<名字>.png` 里的名字。
#[track_caller]
fn texture(path: &str) -> &str {
    path.strip_prefix("textures/entity/banner/").and_then(|p| p.strip_suffix(".png")).unwrap_or_else(|| panic!("应是旗帜图案的贴图：{path}"))
}

impl GuiGraphics for Canvas {
    fn gui_width(&self) -> i32 {
        SCREEN.width
    }
    fn gui_height(&self) -> i32 {
        SCREEN.height
    }
    fn blit(&mut self, texture: &str, x: i32, y: i32, u: f32, v: f32, width: i32, height: i32, texture_width: i32, texture_height: i32, color: u32) {
        self.push(What::Blit, texture, [x, y, width, height], [u, v, width as f32, height as f32, texture_width as f32, texture_height as f32], color);
    }
    fn blit_sprite(&mut self, sprite: &str, x: i32, y: i32, width: i32, height: i32, color: u32) {
        self.push(What::Sprite, sprite, [x, y, width, height], [0.0; 6], color);
    }
    fn text(&mut self, s: &str, x: i32, y: i32, color: u32, _shadow: bool) {
        let w = self.text_width(s);
        self.push(What::Text, s, [x, y, w, 9], [0.0; 6], color);
    }
    fn text_width(&mut self, s: &str) -> i32 {
        6 * s.chars().count() as i32
    }
    fn fill(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, color: u32) {
        self.push(What::Fill, "", [x0, y0, x1 - x0, y1 - y0], [0.0; 6], color);
    }
    fn tooltip(&mut self, lines: &[(String, u32)], x: i32, y: i32) {
        self.tips.extend(lines.iter().map(|l| (l.0.clone(), x, y)));
    }
    fn push_pose(&mut self) {
        self.poses.push(self.now());
    }
    fn pop_pose(&mut self) {
        self.pose = Some(self.poses.pop().expect("pop_pose 比 push_pose 多"));
    }
    fn pose_translate(&mut self, x: f32, y: f32) {
        let [px, py, kx, ky] = self.now();
        self.pose = Some([px + x * kx, py + y * ky, kx, ky]);
    }
    fn pose_scale(&mut self, x: f32, y: f32) {
        let [px, py, kx, ky] = self.now();
        self.pose = Some([px, py, kx * x, ky * y]);
    }
}

// ---------------- 开着的界面 ----------------

struct Ui {
    g: Game,
    _rules: RulesDir,
    painter: Arc<dyn MenuPainter>,
    inputs: [Slot; 3],
    selected: i8,
    result: Slot,
}

impl Ui {
    /// 打开了，三格都空着。
    fn new() -> Ui {
        let (g, rules) = game();
        let key = MenuTypes::of(&g.hooks).by_name("minecraft:loom").expect("应登记了织布机的菜单");
        let painter = MenuScreens::get(&g.hooks, key).and_then(|s| s.painter.clone()).expect("织布机应登记了自己画的界面");
        assert_eq!(painter.open(), Some((176, 166)), "界面的宽高");
        Ui { g, _rules: rules, painter, inputs: [None, None, None], selected: -1, result: None }
    }

    /// 放着白旗和红染料，32 种可选，没选。
    fn loaded() -> Ui {
        let mut ui = Ui::new();
        ui.inputs = [one("white_banner"), one("red_dye"), None];
        assert_eq!(selectable(&ui.inputs).len(), 32, "前提：32 种可选");
        ui
    }

    /// 服务端说选中了第 `i` 种，结果跟着出来。
    fn select(&mut self, i: usize) {
        let name = selectable(&self.inputs)[i];
        self.selected = i as i8;
        self.result = Some(woven(self.inputs[0].as_ref().expect("放着旗"), name, "red"));
    }

    /// 鼠标在 `mouse`（相对界面左上角）时画的一帧。
    fn frame_at(&self, mouse: (i32, i32)) -> Canvas {
        let view = BlockMenuView { pos: glam::IVec3::ZERO, extra: &[self.selected as u8], inputs: &self.inputs, maps: &[None, None, None], result: self.result.clone(), left: LEFT, top: TOP };
        self.painter.see_block(&view, &[const { None }; 36]);
        let mut c = Canvas::default();
        self.painter.draw(&mut c, MenuPart::Below { mouse: (LEFT + mouse.0, TOP + mouse.1), partial: 0.0 });
        self.painter.draw(&mut c, MenuPart::Above);
        assert!(c.poses.is_empty(), "push_pose 比 pop_pose 多");
        c
    }

    fn frame(&self) -> Canvas {
        self.frame_at(AWAY)
    }

    fn bus(&self) -> &ClientBus {
        ClientBus::of(&self.g.hooks)
    }

    /// 滚轮，往上是正的。返回界面用掉了没有。
    fn wheel(&self, dy: f64) -> bool {
        self.painter.mouse_scrolled((LEFT + 80, TOP + 30), dy)
    }

    /// 在 (x, y)（相对界面左上角）按下左键。
    fn press(&self, x: i32, y: i32) -> MenuClick {
        let (x, y) = (LEFT + x, TOP + y);
        if self.bus().fire::<MousePressedPre>(&mut ScreenMouse::new(SCREEN, x as f64, y as f64, 1, false, false)) {
            return MenuClick::Handled;
        }
        self.painter.mouse_clicked((x, y), 0)
    }

    /// 按着左键挪到 (x, y)（相对界面左上角）。
    fn drag(&self, x: f64, y: f64) -> bool {
        assert!(self.bus().has::<MouseDraggedPre>(), "界面应收拖动");
        self.bus().fire::<MouseDraggedPre>(&mut ScreenDrag::new(SCREEN, (LEFT as f64 + x, TOP as f64 + y), 1, (0.0, 1.0)))
    }

    fn release(&self) {
        self.bus().fire::<MouseReleasedPre>(&mut ScreenMouse::new(SCREEN, (LEFT + 125) as f64, (TOP + 30) as f64, 1, false, false));
    }

    /// 现在画着从第几行起的四行，滚动条在 `y`；看到的正好是那 16 种，点到的就是看到的那种。
    #[track_caller]
    fn assert_rows(&self, row: usize, y: i32, why: &str) {
        let c = self.frame();
        assert_eq!(c.scroller(), (true, y), "{why}：滚动条");
        let seen = c.patterns();
        let list = selectable(&self.inputs);
        let want: Vec<&str> = list[row * 4..row * 4 + 16].iter().map(|n| short(n)).collect();
        assert_eq!(seen, want, "{why}：应从第 {row} 行起");
        for (k, &(_, x, y)) in c.buttons().iter().enumerate() {
            let MenuClick::ButtonWith(id, sound) = self.press(x + 7, y + 7) else { panic!("{why}：点 ({x}, {y}) 的按钮应发出去") };
            self.release();
            assert_eq!((short(list[id as usize]), sound), (seen[k], "ui.loom.select_pattern"), "{why}：点到的就是看到的");
        }
    }
}

fn one(name: &str) -> Slot {
    Some(stack(name, 1))
}

/// 从 (60, 13) 起 14 像素一格，前 `n` 个按钮，都是 `kind`。
fn grid(n: i32, kind: &'static str) -> Vec<(&'static str, i32, i32)> {
    (0..n).map(|i| (kind, 60 + i % 4 * 14, 13 + i / 4 * 14)).collect()
}

const NO_BANNER: (&str, [i32; 4]) = ("slot/banner", [13, 26, 16, 16]);
const NO_DYE: (&str, [i32; 4]) = ("slot/dye", [33, 26, 16, 16]);
const NO_PATTERN: (&str, [i32; 4]) = ("slot/banner_pattern", [23, 45, 16, 16]);
const DISABLED: (&str, [i32; 4]) = ("loom/scroller_disabled", [119, 13, 12, 15]);
const ENABLED: (&str, [i32; 4]) = ("loom/scroller", [119, 13, 12, 15]);
const ERROR: (&str, [i32; 4]) = ("loom/error", [138, 52, 26, 26]);

// ---------------- 画面 ----------------

// vanilla-extra-loom / 织布机的界面 / 画面（空的）；背景、标题的位置，标题比平常高 2
#[test]
fn empty_screen() {
    let c = Ui::new().frame();
    let back = &c.pieces[0];
    assert_eq!((back.what, back.name.as_str(), back.color), (What::Blit, "textures/gui/container/loom.png", PLAIN), "最先画背景");
    assert!(back.is_at(0, 0, 176, 166) && near(&back.uv, &[0.0, 0.0, 176.0, 166.0, 256.0, 256.0]), "{back:?}");
    assert_eq!(c.sprites(), [NO_BANNER, NO_DYE, NO_PATTERN, DISABLED]);
    assert_eq!(c.of(What::Blit).count(), 1, "没有图案，没有预览");
    assert_eq!((c.of(What::Fill).count(), c.tips.len()), (0, 0));
    let texts: Vec<_> = c.of(What::Text).map(|p| (p.name.as_str(), p.at[0], p.at[1], p.color)).collect();
    assert_eq!(texts, [("container.loom", 8.0, 4.0, 0xFF40_4040), ("container.inventory", 8.0, 72.0, 0xFF40_4040)]);
}

// vanilla-extra-loom / 织布机的界面 / 画面：三个空格子的底图各看各的，只放了一样没有按钮
#[test]
fn slot_backgrounds() {
    for (inputs, want) in [
        ([one("white_banner"), None, None], vec![NO_DYE, NO_PATTERN, DISABLED]),
        ([None, one("red_dye"), None], vec![NO_BANNER, NO_PATTERN, DISABLED]),
        ([None, None, one("creeper_banner_pattern")], vec![NO_BANNER, NO_DYE, DISABLED]),
    ] {
        let mut ui = Ui::new();
        ui.inputs = inputs.clone();
        assert_eq!(ui.frame().sprites(), want, "{inputs:?}");
    }
}

// vanilla-extra-loom / 织布机的界面 / 画面（放了旗和染料的）
#[test]
fn banner_and_dye() {
    let ui = Ui::loaded();
    let c = ui.frame();
    assert_eq!(c.others(), [NO_PATTERN, ENABLED]);
    assert_eq!(c.buttons(), grid(16, "pattern"), "4×4 个按钮");
    let want: Vec<&str> = NO_ITEM_REQUIRED[..16].iter().map(|n| short(n)).collect();
    assert_eq!(c.patterns(), want);
    assert_eq!(c.preview(), [], "没选，没有预览");
    assert!(c.tips.is_empty(), "鼠标不在按钮上");
}

// vanilla-extra-loom / 织布机的界面 / 画面（滚到底的）
#[test]
fn scrolled_to_the_end() {
    let mut ui = Ui::loaded();
    let i = circle();
    assert!((16..32).contains(&i), "前提：圆形在后 16 种里");
    ui.select(i);
    assert!(ui.frame().buttons().iter().all(|b| b.0 == "pattern"), "选中的在下面，看不见");
    ui.wheel(-4.0);
    ui.assert_rows(4, 54, "滚到底");
    let mut want = grid(16, "pattern");
    want[i - 16].0 = "pattern_selected";
    let c = ui.frame();
    assert_eq!(c.buttons(), want, "选中的滚出来了");
    assert_eq!(c.others(), [NO_PATTERN, ("loom/scroller", [119, 54, 12, 15])]);
}

// vanilla-extra-loom / 织布机的界面 / 画面（选中一种的）：选中的、鼠标指着的、平常的各一张底图，指着的有提示
#[test]
fn selected_and_highlighted() {
    let mut ui = Ui::loaded();
    ui.select(5);
    let mut want = grid(16, "pattern");
    want[5].0 = "pattern_selected";
    assert_eq!(ui.frame().buttons(), want);

    // 第 6 个在 (88, 27)，14×14：四个角都算，往外一个像素就不算
    let tip = |mouse: (i32, i32)| {
        let c = ui.frame_at(mouse);
        let lit: Vec<usize> = c.buttons().iter().enumerate().filter(|b| b.1.0 == "pattern_highlighted").map(|b| b.0).collect();
        assert_eq!(c.buttons()[5].0, "pattern_selected", "{mouse:?}：选中的一直是那张底图");
        (lit, c.tips)
    };
    let key = |i: usize, color: &str| format!("block.minecraft.banner.{}.{color}", short(NO_ITEM_REQUIRED[i]));
    for mouse in [(88, 27), (101, 27), (88, 40), (101, 40)] {
        assert_eq!(tip(mouse), (vec![6], vec![(key(6, "red"), LEFT + mouse.0, TOP + mouse.1)]), "鼠标在 {mouse:?}");
    }
    assert_eq!(tip((102, 27)).0, [7], "右边一个");
    assert_eq!(tip((88, 26)).0, [2], "上边一个");
    // 指着选中的：不变亮，没有提示
    assert_eq!(tip((80, 30)), (vec![], vec![]), "指着选中的");
    // 按钮外面
    for mouse in [(59, 20), (116, 20), (70, 12), (70, 69)] {
        assert_eq!(tip(mouse), (vec![], vec![]), "鼠标在 {mouse:?}");
    }

    // 提示里的颜色是染料的；滚过以后指的是看到的那种
    ui.inputs[1] = one("light_blue_dye");
    ui.wheel(-4.0);
    assert_eq!(ui.frame_at((88, 27)).tips, [(key(22, "light_blue"), LEFT + 88, TOP + 27)]);
}

// vanilla-extra-loom / 织布机的界面 / 画面（选中一种的）：右边的预览是底色加每一层
#[test]
fn preview_shows_every_layer() {
    let mut ui = Ui::loaded();
    ui.select(5);
    let name = short(NO_ITEM_REQUIRED[5]);
    assert_eq!(ui.frame().preview(), [("base", WHITE), (name, RED)]);

    // 旗上原来有的在下面；颜色各是各的
    ui.inputs = [Some(banner("blue", 1, 1)), one("white_dye"), None];
    ui.result = Some(woven(ui.inputs[0].as_ref().unwrap(), name, "white"));
    let c = ui.frame();
    assert_eq!(c.preview(), [("base", BLUE), ("creeper", RED), (name, WHITE)]);
    assert!(!c.has_error());

    // 原版没有的图案和世界里的旗一样跳过，不去找贴图
    let mut out = ui.result.unwrap();
    let mut all = layers(&out);
    let odd = Pattern::Direct { asset_id: "minecraft:rmc_test_none".into(), translation_key: "x".into() };
    all.insert(1, Layer { pattern: odd, color: 0 });
    set_layers(&mut out, &all);
    assert_eq!(layers(&out).len(), 3, "前提：多了一层");
    ui.result = Some(out);
    assert_eq!(ui.frame().preview(), [("base", BLUE), ("creeper", RED), (name, WHITE)]);
}

// vanilla-extra-loom / 织布机的界面 / 画面（放了旗帜图案的）
#[test]
fn pattern_item() {
    let mut ui = Ui::loaded();
    ui.inputs[2] = one("creeper_banner_pattern");
    ui.select(0);
    let c = ui.frame();
    assert_eq!(c.others(), [DISABLED], "三格都放着东西，滚动条是灰的");
    assert_eq!(c.buttons(), grid(1, "pattern_selected"));
    assert_eq!(c.patterns(), ["creeper"]);
    assert_eq!(c.preview(), [("base", WHITE), ("creeper", RED)]);
    // 没有画出来的按钮点不着
    assert!(matches!(ui.press(67, 20), MenuClick::ButtonWith(0, "ui.loom.select_pattern")), "那一个点得着");
    assert_eq!(ui.press(81, 20), MenuClick::Pass, "旁边是空的");
}

// vanilla-extra-loom / 织布机的界面 / 画面（满 6 层的）
#[test]
fn six_layers() {
    let mut ui = Ui::loaded();
    let with = |n| Some(banner("white", n, 1));
    ui.inputs[0] = with(6);
    let c = ui.frame();
    assert_eq!(c.sprites(), [NO_PATTERN, DISABLED, ERROR], "红叉，没有按钮，滚动条是灰的");
    assert_eq!(c.preview(), [], "没有预览");
    assert_eq!(ui.press(67, 20), MenuClick::Pass, "没有按钮可点");
    // 结果格里就是有东西也不画预览（26.3 `containerChanged`：满了就把 `resultBannerPatterns` 清掉）
    ui.result = with(6);
    assert_eq!((ui.frame().preview(), ui.frame().has_error()), (vec![], true));
    // 只看旗，不看染料
    (ui.inputs[1], ui.result) = (None, None);
    assert_eq!(ui.frame().sprites(), [NO_DYE, NO_PATTERN, DISABLED, ERROR], "没放染料也有红叉");

    // 对照：5 层的没有叉，出来的 6 层都画
    ui.inputs = [with(5), one("red_dye"), None];
    ui.select(5);
    let c = ui.frame();
    assert!(!c.has_error(), "5 层的没有叉");
    assert_eq!((c.buttons().len(), c.preview().len()), (16, 7), "底色加 6 层");
}

// ---------------- 滚动 ----------------

// vanilla-extra-loom / 织布机的界面 / 滚动（滚轮）
#[test]
fn wheel_scrolls() {
    let ui = Ui::loaded();
    ui.assert_rows(0, 13, "刚打开");
    // 一格走 1/4，滚动条走 (int)(41 × 走了多少)
    for (row, y) in [(1, 23), (2, 33), (3, 43), (4, 54), (4, 54)] {
        ui.wheel(-1.0);
        ui.assert_rows(row, y, "往下一格");
    }
    for (row, y) in [(3, 43), (2, 33), (1, 23), (0, 13), (0, 13)] {
        ui.wheel(1.0);
        ui.assert_rows(row, y, "往上一格");
    }
    // 半格：滚动条走 1/8，行数四舍五入
    ui.wheel(-0.5);
    ui.assert_rows(1, 18, "往下半格");
    ui.wheel(-100.0);
    ui.assert_rows(4, 54, "一下滚很多");
}

// vanilla-extra-loom / 织布机的界面 / 滚动（拖滚动条）
#[test]
fn dragging_scrolls() {
    let ui = Ui::loaded();
    ui.frame();
    ui.drag(125.0, 60.0);
    ui.assert_rows(0, 13, "没按着滚动条");
    let on_scroller = |x, y| {
        let c = ui.press(x, y);
        assert!(!matches!(c, MenuClick::Button(_) | MenuClick::ButtonWith(..)), "按滚动条不是按按钮：{c:?}");
    };
    on_scroller(125, 20);
    // (y − 13 − 7.5) / 41，行数是它乘 4 四舍五入
    for (y, row, bar) in [(41.0, 2, 33), (30.75, 1, 23), (200.0, 4, 54), (51.25, 3, 43), (-50.0, 0, 13)] {
        // 横着挪出去也算
        ui.drag(if row % 2 == 0 { 125.0 } else { 300.0 }, y);
        // 看一眼不能松手：只看画的，不点
        let c = ui.frame();
        assert_eq!(c.scroller(), (true, bar), "拖到 {y}");
        assert_eq!(c.patterns()[0], short(NO_ITEM_REQUIRED[row * 4]), "拖到 {y}");
    }
    ui.drag(125.0, 200.0);
    ui.release();
    ui.assert_rows(4, 54, "拖到最后一行");
    ui.drag(125.0, 0.0);
    ui.assert_rows(4, 54, "松开以后再挪");
}

// vanilla-extra-loom / 织布机的界面 / 滚动（拖滚动条）：从 x 119..131、y 9..65 里按下才算
#[test]
fn where_dragging_starts() {
    let ui = Ui::loaded();
    for ((x, y), starts) in [
        ((119, 9), true),
        ((130, 9), true),
        ((119, 64), true),
        ((130, 64), true),
        ((119, 8), false),
        ((119, 65), false),
        ((118, 30), false),
        ((131, 30), false),
    ] {
        ui.wheel(100.0);
        ui.assert_rows(0, 13, "前提：在最上面");
        ui.press(x, y);
        ui.drag(125.0, 200.0);
        ui.release();
        let (row, bar) = if starts { (4, 54) } else { (0, 13) };
        ui.assert_rows(row, bar, &format!("从 ({x}, {y}) 拖"));
    }
}

// vanilla-extra-loom / 织布机的界面 / 滚动：只有 1 种时滚动条是灰的，滚不动
#[test]
fn one_pattern_does_not_scroll() {
    let mut ui = Ui::loaded();
    ui.frame();
    ui.wheel(-4.0);
    ui.assert_rows(4, 54, "前提：32 种时滚得动");
    ui.inputs[2] = one("creeper_banner_pattern");
    ui.select(0);
    let check = |why: &str| {
        let c = ui.frame();
        assert_eq!((c.scroller(), c.patterns()), ((false, 13), vec!["creeper"]), "{why}");
    };
    check("放进去以后回到最上面");
    ui.wheel(-1.0);
    check("滚轮");
    ui.press(125, 20);
    ui.drag(125.0, 200.0);
    ui.release();
    check("拖");
    // 拿走以后又是 32 种，从头看起
    (ui.inputs[2], ui.selected, ui.result) = (None, -1, None);
    ui.assert_rows(0, 13, "拿走以后");
    ui.wheel(-1.0);
    ui.assert_rows(1, 23, "又滚得动了");
}

// vanilla-extra-loom / 织布机的界面 / 滚动：换染料还在原来那一行，拿走染料再放回到最上面（26.3 `containerChanged`）
#[test]
fn scroll_position_when_the_items_change() {
    let mut ui = Ui::loaded();
    ui.frame();
    ui.wheel(-3.0);
    ui.assert_rows(3, 43, "前提");
    ui.inputs[1] = one("blue_dye");
    ui.assert_rows(3, 43, "换染料");
    ui.inputs[1] = None;
    assert_eq!(ui.frame().buttons(), [], "前提：没有按钮了");
    ui.wheel(-1.0);
    ui.inputs[1] = one("blue_dye");
    ui.assert_rows(0, 13, "拿走再放回");
}

// vanilla-extra-loom / 织布机的界面 / 滚动：关上以后不留着
#[test]
fn closing_forgets_the_scroll() {
    let ui = Ui::loaded();
    ui.frame();
    ui.wheel(-4.0);
    ui.assert_rows(4, 54, "前提：滚到底了");
    // 按着滚动条的时候关上
    ui.press(125, 50);
    ui.painter.close();
    // 开着别的容器：滚轮和拖动不归织布机管
    assert!(!ui.wheel(-1.0), "关上以后不应吃掉滚轮");
    assert!(!ui.drag(125.0, 200.0), "关上以后不应吃掉拖动");
    assert_eq!(ui.painter.open(), Some((176, 166)));
    ui.assert_rows(0, 13, "再打开在最上面");

    ui.press(125, 20);
    ui.painter.close();
    assert_eq!(ui.painter.open(), Some((176, 166)));
    ui.frame();
    ui.drag(125.0, 200.0);
    ui.assert_rows(0, 13, "再打开时没按着滚动条");
}

// vanilla-extra-loom / 织布机的界面：需求里的"点图案 SHALL 放 `ui.loom.select_pattern`"，点不中的不管
#[test]
fn clicks() {
    let mut ui = Ui::new();
    ui.frame();
    assert_eq!(ui.press(67, 20), MenuClick::Pass, "什么也没放，没有按钮");
    ui.inputs = [one("white_banner"), one("red_dye"), None];
    ui.frame();
    let hit = |i| MenuClick::ButtonWith(i, "ui.loom.select_pattern");
    for (x, y, want) in [(60, 13, hit(0)), (73, 26, hit(0)), (74, 13, hit(1)), (60, 27, hit(4)), (115, 68, hit(15))] {
        assert_eq!(ui.press(x, y), want, "点 ({x}, {y})");
        ui.release();
    }
    // 按钮外面、三个原料格上、结果格上：照平常点格子
    for (x, y) in [(59, 13), (60, 12), (116, 68), (115, 69), (20, 30), (150, 60), (10, 90)] {
        assert_eq!(ui.press(x, y), MenuClick::Pass, "点 ({x}, {y})");
        ui.release();
    }
    // 已经选着的也照样发、照样响（26.3 `clickMenuButton` 返回真）
    ui.select(5);
    ui.frame();
    assert_eq!(ui.press(75, 28), hit(5), "点选着的");
}

/// 各种样子的界面用到的贴图，`assets` 认的名字（不带 `textures/` 和 `.png`）。
pub fn textures() -> BTreeSet<String> {
    let mut looks = vec![Ui::new().frame()];
    let mut ui = Ui::loaded();
    ui.select(5);
    looks.push(ui.frame_at((61, 14)));
    ui.wheel(-4.0);
    looks.push(ui.frame());
    ui.inputs[0] = Some(banner("white", 6, 1));
    looks.push(ui.frame());
    for (item, _) in crate::loom::PATTERN_ITEMS {
        ui.inputs = [one("white_banner"), one("red_dye"), one(&format!("{item}_banner_pattern"))];
        ui.select(0);
        looks.push(ui.frame());
    }
    let pieces = looks.iter().flat_map(|c| &c.pieces);
    pieces
        .filter_map(|p| match p.what {
            What::Sprite => Some(format!("minecraft:gui/sprites/{}", p.name)),
            What::Blit => {
                let path = p.name.strip_prefix("textures/").and_then(|n| n.strip_suffix(".png"));
                Some(format!("minecraft:{}", path.unwrap_or_else(|| panic!("不是贴图文件的名字：{}", p.name))))
            }
            _ => None,
        })
        .collect()
}
