//! 场景测试：能力 parcool 的登记、按键和体力条（openspec 变更 parcool-mod）。动作的场景在 `src/action.rs` 里。

use modapi::client::{ClientContent, ClientTick, GuiGraphics, KEY_UNBOUND, LocalPlayer};
use modapi::player::collide::Blocks;
use modapi::player::{GameMode, Keys, Options, Player, PlayerExt};
use modapi::{AIR, BlockId, DVec3, Effect, Env, Hooks, STONE, Stack};
use modtest::client::Recorded;
use parcool::action::Parkour;

struct Floor;
impl Blocks for Floor {
    fn block(&self, _: i32, y: i32, _: i32) -> BlockId {
        if y < 64 { STONE } else { AIR }
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

/// 体力条只看得到这些。
struct Local<'a>(&'a Player);
impl LocalPlayer for Local<'_> {
    fn food_level(&self) -> i32 {
        20
    }
    fn saturation(&self) -> f32 {
        5.0
    }
    fn exhaustion(&self) -> f32 {
        0.0
    }
    fn health(&self) -> f32 {
        20.0
    }
    fn max_health(&self) -> f32 {
        20.0
    }
    fn absorption(&self) -> f32 {
        0.0
    }
    fn main_hand(&self) -> Option<Stack> {
        None
    }
    fn off_hand(&self) -> Option<Stack> {
        None
    }
    fn can_hurt(&self) -> bool {
        self.0.mode == GameMode::Survival
    }
    fn has_effect(&self, _: Effect) -> bool {
        false
    }
    fn can_eat(&self, _: bool) -> bool {
        false
    }
    fn peaceful(&self) -> bool {
        false
    }
    fn natural_regeneration(&self) -> bool {
        true
    }
    fn extension(&self) -> Option<&dyn PlayerExt> {
        self.0.ext.0.as_deref()
    }
}

fn load() -> Hooks {
    modapi::build(&[&parcool::MOD], &Env::default()).unwrap_or_else(|e| panic!("{e}"))
}

fn step(hooks: &Hooks, p: &mut Player, keys: Keys) {
    p.install_ext(hooks);
    p.tick(&Floor, keys, &Options::default());
    ClientContent::of(hooks).fire_client_tick(&ClientTick { player: &Local(p) });
}

/// 体力条画了几格。
fn cells(hooks: &Hooks, p: &Player) -> usize {
    let mut rec = Recorded::new(400, 240);
    assert_eq!(rec.gui_width(), 400);
    modtest::client::draw_hud(ClientContent::of(hooks), &Local(p), &mut rec, 1.0, 0);
    rec.using("parcool:textures/gui/stamina_bar.png").len()
}

#[test]
fn default_keys() {
    let hooks = load();
    let keys = ClientContent::of(&hooks).keys();
    let key = |n: &str| keys.iter().find(|k| k.name() == format!("key.parcool.{n}")).unwrap_or_else(|| panic!("没有 {n}")).default_key();
    // USB HID 用法码：C 6、R 21、空格 44、左 Ctrl 224；鼠标键和不绑是 KEY_UNBOUND
    assert_eq!([key("Crawl"), key("Dodge"), key("FastRun"), key("WallJump"), key("Vault"), key("Flipping")], [6, 21, 224, 44, KEY_UNBOUND, KEY_UNBOUND]);
    assert_eq!(keys.len(), 13);
}

#[test]
fn bar_shows_while_stamina_changes() {
    let hooks = load();
    let mut p = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    for _ in 0..200 {
        step(&hooks, &mut p, Keys::default());
    }
    assert_eq!(p.ext.get::<Parkour>().expect("装上了").stamina.value, 2000);
    assert_eq!(cells(&hooks, &p), 0, "体力没变过 40 刻就不画");
    let dodge = ClientContent::of(&hooks).keys().iter().find(|k| k.name() == "key.parcool.Dodge").unwrap().clone();
    dodge.press();
    step(&hooks, &mut p, Keys { left: true, ..Default::default() });
    dodge.release();
    step(&hooks, &mut p, Keys::default());
    assert_eq!(p.ext.get::<Parkour>().unwrap().stamina.value, 1920);
    assert_eq!(cells(&hooks, &p), 10);
    p.mode = GameMode::Creative;
    assert_eq!(cells(&hooks, &p), 0, "创造模式不画");
}

/// 25×25 的浅水，中间一截是往东流的（同 `crates/sim/tests/fluid_baseline.rs` 的「浅水」）。
struct Shallow;
impl Blocks for Shallow {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        let water = modapi::reg().default_of("water").expect("有水");
        match y {
            ..64 => STONE,
            64 if x.abs() <= 12 && z.abs() <= 12 => match x {
                0..=4 => modapi::reg().with(water, "level", ["1", "2", "3", "4", "5"][x as usize]),
                _ => water,
            },
            _ => AIR,
        }
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

/// parcool / 土狼时间 / 浅水里走跳：轨迹是搬成模组之前的底层算出来的（那时 ParCool 总是开着）。
#[test]
fn shallow_water_walk_as_before() {
    let hooks = load();
    let none = Keys::default();
    let plan = [
        (none, 15),
        (Keys { forward: true, ..none }, 15),
        (Keys { forward: true, jump: true, ..none }, 15),
        (Keys { shift: true, ..none }, 10),
        (Keys { forward: true, sprint: true, ..none }, 25),
        (Keys { left: true, jump: true, ..none }, 10),
    ];
    let mut p = Player::new(DVec3::new(0.5, 64.0, -6.5), GameMode::Survival);
    p.install_ext(&hooks);
    let mut got = Vec::new();
    for (keys, n) in plan {
        for _ in 0..n {
            p.tick(&Shallow, keys, &Options::default());
            got.push(format!("{:?} {:?} {:?} {:?} {} {} {}", p.pos.to_array(), p.delta.to_array(), p.water, p.lava, p.swimming, p.eye_water, p.eye_lava));
        }
    }
    let want: Vec<&str> = include_str!("../data/shallow_water.txt").lines().collect();
    assert_eq!(got.len(), want.len());
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        assert_eq!(g, w, "第 {} 刻", i + 1);
    }
}
