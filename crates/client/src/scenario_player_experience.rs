//! 场景测试：经验的存读、经验条、死亡界面的分数（openspec 变更 commands-experience，specs/player-experience/spec.md）。
//! 照原版 26.3 `client/gui/contextualbar/{ExperienceBar,ContextualBar}.java`、`client/gui/screens/DeathScreen.java`。
//!
//! 画面用假的原版 jar 建界面、画进画布，看画布里有哪些四边形；假 jar 里没有字体，每个字是 5×8 的缺字框，各占图集里的一格。
//! 两条画 HUD 的路：`Gui::walk_hud`，和不逐层画时 `main.rs` 调的 `Gui::contextual`。
//! 别的场景在 `crates/sim/tests/scenario/player_experience.rs`、`crates/game/tests/scenario/player_experience.rs`。

use crate::gui::Gui;
use crate::gui::canvas::{Canvas, argb};
use crate::gui::death::Death;
use crate::gui::experience::{at, filled, shown};
use crate::gui::hudwalk::{HudState, Sleep};
use crate::inventory::Inventory;
use crate::save::PlayerData;
use gfx::GuiVertex;
use modapi::Hooks;
use modapi::client::ClientContent;
use modapi::client::event::ClientBus;
use sim::experience::Xp;
use sim::player::{GameMode, Player};
use std::io::Write;
use std::path::PathBuf;

// ---------------- 辅助 ----------------

const BACK: &str = "hud/experience_bar_background";
const FRONT: &str = "hud/experience_bar_progress";
const LOCATOR: &str = "hud/locator_bar_background";
const GREEN: u32 = 0xFF80_FF20;
const BLACK: u32 = 0xFF00_0000;
const WHITE: u32 = 0xFFFF_FFFF;
const YELLOW: u32 = 0xFFFF_FF55;

/// 系统临时目录下的 `rmc-test-<进程号>-xp-<测试名>`，丢掉时删除。
struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 182×5 的纯色图。
fn png(c: [u8; 4]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, 182, 5);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().expect("写 png 头").write_image_data(&c.repeat(182 * 5)).expect("写 png 像素");
    out
}

/// 用假的原版 jar 建界面，427×240。先绑定 `Temp`、后绑定 `Gui`，这样 jar 先关、目录后删。
fn gui(test: &str) -> (Temp, Gui) {
    let tmp = Temp(std::env::temp_dir().join(format!("rmc-test-{}-xp-{test}", std::process::id())));
    let _ = std::fs::remove_dir_all(&tmp.0);
    std::fs::create_dir_all(&tmp.0).expect("建临时目录");
    let p = tmp.0.join("client.jar");
    let mut z = zip::ZipWriter::new(std::fs::File::create(&p).expect("建假的原版 jar"));
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let files = [
        (format!("textures/gui/sprites/{BACK}.png"), png([40, 40, 40, 255])),
        (format!("textures/gui/sprites/{FRONT}.png"), png([128, 255, 32, 255])),
        (format!("textures/gui/sprites/{LOCATOR}.png"), png([80, 80, 80, 255])),
        ("lang/en_us.json".to_string(), br#"{"gui.experience.level":"%s","deathScreen.score.value":"Score: %s","deathScreen.title":"You Died!"}"#.to_vec()),
    ];
    for (name, bytes) in files {
        z.start_file(format!("assets/minecraft/{name}"), opt).expect("写 zip 条目");
        z.write_all(&bytes).expect("写 zip 条目");
    }
    z.finish().expect("写完 zip");
    let jar = assets::Jar::open(&p).unwrap_or_else(|e| panic!("打不开假的原版 jar：{}", e.0));
    let mut g = Gui::new(Some(jar), None, "en_us");
    g.size = (427.0, 240.0);
    (tmp, g)
}

fn xp(level: i32, progress: f32) -> Xp {
    let mut x = Xp::default();
    (x.level, x.progress) = (level, progress);
    x
}

/// 照完整的层顺序画一帧（缩放 1），没有装模组。
fn walk(g: &mut Gui, mode: GameMode, xp: Xp) -> Canvas {
    let mut p = Player::new(glam::DVec3::new(0.5, 64.0, 0.5), mode);
    p.xp = xp;
    let (hooks, inv) = (Hooks::empty(), Inventory::default());
    let s = HudState { player: &p, inv: &inv, level: None, partial_tick: 0.5, hidden: false, scoped: false, first_person: true, no_hotbar: false, no_chat: false, ticks: 0, sleep: Sleep::default() };
    let mut cv = Canvas::new(1.0, g.atlas.white);
    g.walk_hud(&mut cv, ClientContent::of(&hooks), ClientBus::of(&hooks), &s);
    cv
}

/// 不逐层画的那条路。
fn direct(g: &mut Gui, mode: GameMode, xp: Xp) -> Canvas {
    let mut p = Player::new(glam::DVec3::new(0.5, 64.0, 0.5), mode);
    p.xp = xp;
    let mut cv = Canvas::new(1.0, g.atlas.white);
    g.contextual(&mut cv, &p);
    cv
}

/// 一个四边形：(左上角, 右下角, 贴图左上角, 贴图右下角)。
type Quad = ([f32; 2], [f32; 2], [f32; 2], [f32; 2]);

fn quad(q: &[GuiVertex]) -> Quad {
    let mut r = ([f32::MAX; 2], [f32::MIN; 2], [f32::MAX; 2], [f32::MIN; 2]);
    for p in q {
        for i in 0..2 {
            r.0[i] = r.0[i].min(p.pos[i]);
            r.1[i] = r.1[i].max(p.pos[i]);
            r.2[i] = r.2[i].min(p.uv[i]);
            r.3[i] = r.3[i].max(p.uv[i]);
        }
    }
    r
}

/// 画布里用精灵 `name` 画的四边形：(左上角, 右下角, 取了贴图左边多宽)。
fn sprite(g: &mut Gui, cv: &Canvas, name: &str) -> Vec<([f32; 2], [f32; 2], f32)> {
    let r = g.sprite(name).unwrap_or_else(|| panic!("假的原版 jar 里应有 {name}"));
    let (x0, y0, x1, y1) = (r.x as f32, r.y as f32, (r.x + r.w) as f32, (r.y + r.h) as f32);
    let inside = |q: &Quad| q.2[0] >= x0 && q.2[1] >= y0 && q.3[0] <= x1 && q.3[1] <= y1;
    cv.verts.chunks(6).map(quad).filter(inside).map(|q| {
        assert_eq!((q.2[0], q.2[1], q.3[1]), (x0, y0, y1), "{name} 从贴图的左边取，高取满");
        (q.0, q.1, q.3[0] - q.2[0])
    }).collect()
}

/// 画布里这种颜色的四边形。
fn colored(cv: &Canvas, color: u32) -> Vec<Quad> {
    cv.verts.chunks(6).filter(|q| q[0].color == argb(color)).map(quad).collect()
}

/// 在 (x, y) 写这几个字会画出哪些四边形。
fn written(g: &mut Gui, s: &str, x: f32, y: f32) -> Vec<Quad> {
    let mut cv = Canvas::new(1.0, g.atlas.white);
    g.text(&mut cv, s, x, y, WHITE, false);
    cv.verts.chunks(6).map(quad).collect()
}

// ---------------- 存和读 ----------------

/// 存成 JSON 文本。
fn save(p: &Player) -> String {
    serde_json::to_string(&PlayerData::capture(p, &Inventory::default())).expect("存不成 JSON")
}

/// 从 JSON 文本读进一个新的玩家。
fn load(text: &str) -> Player {
    let data: PlayerData = serde_json::from_str(text).unwrap_or_else(|e| panic!("读不了：{e}"));
    let mut p = Player::new(glam::DVec3::ZERO, GameMode::Survival);
    data.restore_vitals(&mut p);
    p
}

fn experienced() -> Player {
    let mut p = Player::new(glam::DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    (p.xp.level, p.xp.progress, p.xp.total, p.xp.score) = (7, 0.4, 120, 33);
    p
}

// player-experience / 玩家的经验 / 存和读
#[test]
fn save_and_load() {
    let x = load(&save(&experienced())).xp;
    assert_eq!((x.level, x.progress.to_bits(), x.total, x.score), (7, 0.4f32.to_bits(), 120, 33));
}

// player-experience / 玩家的经验 / 存和读（以前的存档没有这一项，读成 0）
#[test]
fn old_save_has_no_experience() {
    let mut v: serde_json::Value = serde_json::from_str(&save(&experienced())).expect("JSON");
    let gone = v["vitals"].as_object_mut().expect("前提：有 vitals").remove("xp");
    assert!(gone.is_some(), "前提：经验存在 vitals.xp 里");
    let p = load(&v.to_string());
    assert_eq!((p.xp.level, p.xp.progress, p.xp.total, p.xp.score), (0, 0.0, 0, 0));
}

// ---------------- 经验条 ----------------

// player-experience / 经验条 / 生存
#[test]
fn bar_numbers() {
    // 宽是奇数时照整数除法：(427 − 182) / 2 = 122
    assert_eq!(at((320.0, 240.0)), [69.0, 211.0]);
    assert_eq!(at((427.0, 240.0)), [122.0, 211.0]);
    assert_eq!(filled(&xp(7, 0.5)), 91.0);
    assert_eq!(filled(&xp(7, 0.0)), 0.0);
    // (int)(进度 × 183)：不到一个像素不画，快满时正好 182
    assert_eq!(filled(&xp(7, 0.005)), 0.0);
    assert_eq!(filled(&xp(7, 0.999)), 182.0);
    assert_eq!(shown(&xp(7, 0.5)).as_deref(), Some("7"));
    assert_eq!(shown(&xp(0, 0.5)), None);
}

/// 7 级、进度 0.5 该画的：底图、亮的一半、四面黑边的绿色数字。
#[track_caller]
fn check_half(g: &mut Gui, cv: &Canvas, what: &str) {
    assert_eq!(sprite(g, cv, BACK), [([122.0, 211.0], [304.0, 216.0], 182.0)], "{what}：底图");
    assert_eq!(sprite(g, cv, FRONT), [([122.0, 211.0], [213.0, 216.0], 91.0)], "{what}：亮的部分");
    // 一个字宽 6：(427 − 6) / 2 = 210，高 − 24 − 9 − 2 = 205
    assert_eq!(g.text_width("7"), 6.0, "前提：缺字框宽 6");
    assert_eq!(colored(cv, GREEN), written(g, "7", 210.0, 205.0), "{what}：数字");
    let mut edge = Vec::new();
    for (x, y) in [(211.0, 205.0), (209.0, 205.0), (210.0, 206.0), (210.0, 204.0)] {
        edge.extend(written(g, "7", x, y));
    }
    assert_eq!(colored(cv, BLACK), edge, "{what}：黑边");
    // 绿字盖在黑边上面，数字盖在条上面
    let last = |c: u32| cv.verts.iter().rposition(|v| v.color == argb(c)).expect("画了");
    assert!(last(GREEN) > last(BLACK), "{what}：绿字最后画");
}

// player-experience / 经验条 / 生存（逐层画）
#[test]
fn survival_bar_by_layers() {
    let (_tmp, mut g) = gui("layers");
    let cv = walk(&mut g, GameMode::Survival, xp(7, 0.5));
    check_half(&mut g, &cv, "逐层画");
}

// player-experience / 经验条 / 生存（不逐层画）
#[test]
fn survival_bar_direct() {
    let (_tmp, mut g) = gui("direct");
    let cv = direct(&mut g, GameMode::Survival, xp(7, 0.5));
    check_half(&mut g, &cv, "不逐层画");
}

// player-experience / 经验条 / 0 级和创造（0 级）
#[test]
fn level_zero_has_only_background() {
    let (_tmp, mut g) = gui("zero");
    for (what, cv) in [("逐层画", walk(&mut g, GameMode::Survival, xp(0, 0.0))), ("不逐层画", direct(&mut g, GameMode::Survival, xp(0, 0.0)))] {
        assert_eq!(sprite(&mut g, &cv, BACK).len(), 1, "{what}：底图");
        assert!(sprite(&mut g, &cv, FRONT).is_empty(), "{what}：没有亮的部分");
        assert!(colored(&cv, GREEN).is_empty() && colored(&cv, BLACK).is_empty(), "{what}：没有数字");
    }
}

// player-experience / 经验条 / 0 级和创造（创造，旁观一样）
#[test]
fn creative_and_spectator_have_none() {
    let (_tmp, mut g) = gui("creative");
    for mode in [GameMode::Creative, GameMode::Spectator] {
        for cv in [walk(&mut g, mode, xp(7, 0.5)), direct(&mut g, mode, xp(7, 0.5))] {
            assert!(sprite(&mut g, &cv, BACK).is_empty(), "{mode:?}：底图");
            assert!(sprite(&mut g, &cv, FRONT).is_empty(), "{mode:?}：亮的部分");
            assert!(colored(&cv, GREEN).is_empty() && colored(&cv, BLACK).is_empty(), "{mode:?}：数字");
        }
    }
}

/// 两条路各画一帧，要画的是经验条（真）还是定位栏（假），等级的数字有没有。
#[track_caller]
fn check_bar(g: &mut Gui, mode: GameMode, experience: bool, number: bool, what: &str) {
    for (path, cv) in [("逐层画", walk(g, mode, xp(7, 0.5))), ("不逐层画", direct(g, mode, xp(7, 0.5)))] {
        let r = g.sprite(LOCATOR).expect("假的原版 jar 里有定位栏的底");
        let locator = cv.verts.chunks(6).map(quad).any(|q| q.2[0] >= r.x as f32 && q.2[1] >= r.y as f32 && q.3[0] <= (r.x + r.w) as f32 && q.3[1] <= (r.y + r.h) as f32);
        assert_eq!((sprite(g, &cv, BACK).len(), locator), (experience as usize, !experience), "{what}，{path}：（经验条, 定位栏）");
        assert_eq!(!colored(&cv, GREEN).is_empty(), number, "{what}，{path}：数字");
    }
}

// player-experience / 经验条 / 和定位栏同一个位置（`Hud.nextContextualInfoState`、`LocalPlayer.setExperienceValues`）
#[test]
fn shares_the_place_with_the_locator_bar() {
    let (_tmp, mut g) = gui("locator");
    let mut p = Player::new(glam::DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    let mut step = |g: &mut Gui, progress: f32, level: i32, n: usize| {
        (p.xp.progress, p.xp.level) = (progress, level);
        (0..n).for_each(|_| g.bars.recent.tick(&p));
    };
    // 有谁在发信号；背后的也算，所以不用真有这只生物
    use protocol::game::scoreboard::{ClientboundTrackedWaypoint, WaypointIcon, WaypointOperation, WaypointTarget};
    let mut signal = ClientboundTrackedWaypoint {
        operation: WaypointOperation::Track,
        id: protocol::codec::byte_buf_codecs::Either::Left(protocol::Uuid(8)),
        icon: WaypointIcon { style: world::Identifier::parse("minecraft:default").unwrap(), color: Some(0) },
        target: WaypointTarget::Empty,
        slot: None,
    };
    let mut replica = crate::replica::Replica::default();
    replica.waypoints.apply(&signal);
    let eye = crate::gui::bars::Eye { pos: glam::DVec3::ZERO, yaw: 0.0, pitch: 0.0, fov: 70.0, body: glam::DVec3::ZERO };
    g.bars.track(&replica, None, eye, 1.0);

    // 刚进世界，读档读到的进度不算变
    step(&mut g, 0.5, 7, 1);
    check_bar(&mut g, GameMode::Survival, false, true, "刚进世界");
    check_bar(&mut g, GameMode::Creative, false, false, "创造");
    // 变了以后的 100 刻里先画经验条
    step(&mut g, 0.6, 7, 100);
    check_bar(&mut g, GameMode::Survival, true, true, "变了以后第 100 刻");
    check_bar(&mut g, GameMode::Creative, false, false, "创造，刚变过");
    step(&mut g, 0.6, 7, 1);
    check_bar(&mut g, GameMode::Survival, false, true, "过了 100 刻");
    // 只变了等级，进度没变，不算
    step(&mut g, 0.6, 9, 1);
    check_bar(&mut g, GameMode::Survival, false, true, "只加了整级");
    // 没有谁发信号：照旧画经验条
    signal.operation = WaypointOperation::Untrack;
    replica.waypoints.apply(&signal);
    g.bars.track(&replica, None, eye, 1.0);
    check_bar(&mut g, GameMode::Survival, true, true, "没有路径点");
}

// player-experience / 经验条（原版 `ExperienceBar.extractBackground`：`getXpNeededForNextLevel() > 0` 才画条，数字照画）
// 等级大到升级点数溢出成负数时才有，`experience set @s 300000000 levels` 就到。
#[test]
fn no_bar_when_needed_points_overflow() {
    let (_tmp, mut g) = gui("overflow");
    let x = xp(300_000_000, 0.5);
    assert!(x.needed() < 0, "前提：和 Java 一样溢出，是 {}", x.needed());
    let cv = direct(&mut g, GameMode::Survival, x);
    assert_eq!(colored(&cv, GREEN).len(), 9, "9 位数字照画");
    assert!(sprite(&mut g, &cv, BACK).is_empty(), "底图不画");
    assert!(sprite(&mut g, &cv, FRONT).is_empty(), "亮的部分不画");
}

// ---------------- 死亡界面的分数 ----------------

/// 得过 33 分的玩家死了，他的死亡界面。
fn death() -> Death {
    let mut p = Player::new(glam::DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    p.give_xp(33);
    p.hurt(sim::vitals::Cause::Void, 99.0);
    assert!(!p.alive(), "前提：死了");
    Death::new("Player fell out of the world".into(), p.xp.score)
}

// player-experience / 死亡界面的分数 / 分数
#[test]
fn death_screen_score() {
    let (_tmp, g) = gui("score");
    let line = death().score_line(&g);
    assert_eq!(line.iter().map(|(s, _)| s.as_str()).collect::<String>(), "Score: 33");
    let of = |c: u32| line.iter().filter(|(s, k)| *k == c && !s.is_empty()).map(|(s, _)| s.as_str()).collect::<Vec<_>>();
    assert_eq!((of(WHITE), of(YELLOW)), (vec!["Score: "], vec!["33"]), "只有数字是黄色");
}

// player-experience / 死亡界面的分数 / 分数（画在死因下面、居中；点了「标题画面」以后的确认页没有）
#[test]
fn death_screen_draws_score() {
    let (_tmp, mut g) = gui("score_draw");
    let mut d = death();
    let mut cv = Canvas::new(1.0, g.atlas.white);
    d.draw(&mut g, &mut cv);
    // 整行 8 个字框、1 个空格，宽 8 × 6 + 4 = 52；从 427 / 2 − 52 / 2 = 187 起，y 是 100（死因在 85）
    assert_eq!(g.text_width("Score: 33"), 52.0, "前提：每个字框宽 6、空格宽 4");
    let whole = written(&mut g, "Score: 33", 187.0, 100.0);
    assert_eq!(whole.len(), 8, "前提：空格不画");
    assert_eq!(colored(&cv, YELLOW), whole[6..], "数字");
    let white = colored(&cv, WHITE);
    assert!(white.windows(6).any(|w| *w == whole[..6]), "前面的字：{white:?}");

    // 「标题画面」在 (113, 156)，200×20；按钮前 20 刻按不动
    d.ticks = 20;
    g.mouse = (213.0, 166.0);
    let mut choice = None;
    assert!(d.click(&g, &mut choice) && choice.is_none(), "前提：点中了，先问一遍");
    let mut cv = Canvas::new(1.0, g.atlas.white);
    d.draw(&mut g, &mut cv);
    assert!(colored(&cv, YELLOW).is_empty(), "确认页没有分数");
}
