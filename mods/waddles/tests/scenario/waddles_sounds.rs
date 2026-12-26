//! 场景测试：waddles（openspec 变更 mod-entities，specs/waddles/spec.md），sim 侧，不读 jar。
//!
//! 覆盖需求「叫声」里的"挨打和死亡的声音""幼体的平常叫声"（2 个场景）；第 3 个场景"四个声音都解得出来"要读 jar，
//! 在 `crates/audio/tests/integration/jar_waddles_sounds.rs`。
//!
//! 写法照 `waddles.rs`：每个测试先 `modtest::install_test_mods_with(&[&waddles::MOD])`，
//! 建局用 `modtest::Game::new(&[&waddles::MOD], rules)`。
//!
//! 声音从两处收：`Game::sounds()`（`lv.events` 里的 `Event::Sound`）和 `mobs.out.events` 里的 `Event::Cry`
//! （生物的叫声走 `Out::cry`，进的是 `mobs.out.events`，`Game::sounds()` 看不到）。

use modapi::DVec3;
use modtest::sim;
use modtest::{Game, RulesDir};
use sim::level::Event as Ev;
use sim::mob::Kind;

/// 企鹅的种类名。
const PENGUIN: &str = "waddles:adelie_penguin";
const AMBIENT: &str = "waddles:adelie.ambient";
const BABY_AMBIENT: &str = "waddles:adelie.baby.ambient";
const HURT: &str = "waddles:adelie.hurt";
const DEATH: &str = "waddles:adelie.death";

// ---------------- 辅助 ----------------

fn setup() {
    modtest::install_test_mods_with(&[&waddles::MOD]);
}

fn penguin() -> Kind {
    Kind::named(PENGUIN).expect("按全名查得到 waddles:adelie_penguin")
}

/// 只装 `waddles` 的一局；规则目录随返回值一起活着。
fn game() -> (Game, RulesDir) {
    setup();
    let rules = RulesDir::new();
    let g = Game::new(&[&waddles::MOD], rules.path()).expect("waddles 启动成功");
    (g, rules)
}

fn mob(g: &Game, id: u32) -> &sim::mob::Mob {
    g.mobs.get(id).unwrap_or_else(|| panic!("找得到编号 {id} 的生物"))
}

fn spawn_penguin(g: &mut Game, pos: DVec3, baby: bool) -> u32 {
    let id = g.mobs.spawn(penguin(), pos, baby, false);
    let m = mob(g, id);
    assert_eq!(m.kind, penguin(), "前提：放出来的是企鹅");
    assert_eq!(m.baby(), baby, "前提：放的是{}", if baby { "幼体" } else { "成体" });
    id
}

/// 现在两张事件表各有多长（之后用 [`sounds_since`] 只看这之后的声音）。
fn mark(g: &Game) -> (usize, usize) {
    (g.sounds().len(), g.mobs.out.events.len())
}

/// `mark` 之后放过的声音名：`Game::sounds()` 里的 + `mobs.out.events` 里的 `Cry`。
fn sounds_since(g: &Game, (lv_from, mob_from): (usize, usize)) -> Vec<String> {
    let mut out: Vec<String> = g.sounds().into_iter().skip(lv_from).map(|(n, _)| n).collect();
    out.extend(g.mobs.out.events.iter().skip(mob_from).filter_map(|e| if let Ev::Cry { name, .. } = e { Some(name.to_string()) } else { None }));
    out
}

fn count(names: &[String], name: &str) -> usize {
    names.iter().filter(|n| *n == name).count()
}

// ---------------- 叫声 ----------------

// waddles / 叫声 / 挨打和死亡的声音
#[test]
fn hurt_and_death_sounds() {
    let (mut g, _rules) = game();
    let id = spawn_penguin(&mut g, DVec3::new(2.5, 64.0, 0.5), false);

    // 第一步：打一下（伤害 1，不会死）
    let at = mark(&g);
    let i = g.mobs.find(id).expect("找得到企鹅");
    let from = g.player.pos;
    g.mobs.hurt(&g.world, i, 1.0, sim::mob::PLAYER, Some(from), 0.4);
    {
        let m = mob(&g, id);
        assert!(m.alive(), "打一下不应打死");
        assert!(m.health < m.max_hp(), "前提：确实挨了打（血 {}，满血 {}）", m.health, m.max_hp());
    }
    let first = sounds_since(&g, at);
    assert_eq!(count(&first, HURT), 1, "挨打时应放恰好一次 {HURT}：{first:?}");
    assert_eq!(count(&first, DEATH), 0, "没死时不应放 {DEATH}：{first:?}");

    // 等过挨打后的无敌时间，再打死
    g.mob_ticks(20);
    assert!(mob(&g, id).alive(), "前提：打死前还活着");
    let at = mark(&g);
    g.kill(id, true);
    assert!(g.mobs.get(id).map_or(true, |m| !m.alive()), "前提：确实死了");
    let second = sounds_since(&g, at);
    assert_eq!(count(&second, DEATH), 1, "死的时候应放恰好一次 {DEATH}：{second:?}");
}

// waddles / 叫声 / 幼体的平常叫声
#[test]
fn baby_ambient_sound() {
    let (mut g, _rules) = game();
    let start = DVec3::new(4.5, 64.0, 0.5);
    assert!((start.distance(g.player.pos) - 4.0).abs() < 1e-9, "前提：离玩家 4 格");
    spawn_penguin(&mut g, start, true);
    let at = mark(&g);
    g.mob_ticks(4000);
    let heard = sounds_since(&g, at);
    assert!(count(&heard, BABY_AMBIENT) >= 1, "4000 刻里应至少放过一次 {BABY_AMBIENT}（共 {} 个声音）：{heard:?}", heard.len());
    assert_eq!(count(&heard, AMBIENT), 0, "幼体不应放成体的 {AMBIENT}");
}
