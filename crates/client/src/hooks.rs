//! 模组事件在 client 这边的事：启动时扫模组 jar、建事件总线。触发事件、执行命令在 `game::bus`，
//! 事件和命令的定义在 `sim::hooks`。

pub use ::game::bus::*;
use sim::hooks::Hooks;
#[cfg(test)]
use sim::level::{Event as Ev, Level};
use std::path::Path;
use std::sync::{Arc, OnceLock};

static HOOKS: OnceLock<Arc<Hooks>> = OnceLock::new();

/// 启动时最先调一次（`modlist::start`）：用 `modlist::ALL`（给了 `only` 就只装其中这些 id，命令行 `--mods`）和规则目录
/// 建事件总线和注册表，装上注册表（冻结）。模组列表有错、`only` 里有不认识的 id、或者之前有代码碰过注册表时返回出错信息。
///
/// 在这之前先扫 `run/mods/` 的模组 jar（design.md D9）：不在选中的模组里的 jar 拿掉并写警告，装进全局（建注册表时合并
/// jar 里的标签要用）；建好以后对声明了要从 jar 读资源的模组检查 jar 在不在、版本对不对（只写警告）。同一个模组两个 jar
/// 时返回错误。
pub fn load(rules: &Path, only: Option<&[&str]>) -> Result<(), String> {
    // 截图用（mod-worldgen design.md D8）：只装测试模组 rmc_test_g，jar 从 RMC_TEST_JARS 指的目录读
    #[cfg(feature = "testmods")]
    if let Some(dir) = std::env::var_os("RMC_TEST_JARS") {
        modjar::install(modjar::Jars::scan(Path::new(&dir))?)?;
        let hooks = sim::hooks::build_all(&[&modtest::testgen::MOD], &sim::hooks::Env { rules_dir: rules.to_path_buf() })?.install()?;
        let _ = HOOKS.set(Arc::new(hooks));
        return Ok(());
    }
    load_with(rules, only, &crate::java_mods::options())
}

/// 同 [`load`]，兼容桥的选项另给。这次没有装 Rust 移植版的 jar 交给桥跑（compat-bridge design.md D2、compat-bridge-2 design.md D10），
/// 所以有移植版的模组不写进 `--mods` 就换成跑它的 jar。
pub fn load_with(rules: &Path, only: Option<&[&str]>, java: &jvmbridge::Options) -> Result<(), String> {
    let mut ids: Vec<&str> = modlist::selected(only)?.iter().map(|m| m.id).collect();
    let mut jars = modjar::Jars::scan(&crate::paths::mods())?;
    let ported = ids.clone();
    let bridged = jvmbridge::load(&mut jars, &ported, java);
    ids.extend(bridged.iter().map(|m| m.id));
    jars.check(&ids, &[]);
    for id in &ported {
        if let Some(files) = modlist::resources(id) {
            jars.add_bundled(id, files);
        }
    }
    modjar::install(jars)?;
    let env = sim::hooks::Env { rules_dir: rules.to_path_buf() };
    // 选中的模组后面接兼容桥装的 Java 模组（compat-bridge design.md D2）；流体的展示和试玩视图再另外装测试流体
    // （mod-fluids design.md D7），生物试玩视图装测试生物（mod-entity-ai design.md D12），平常启动没有
    let mut extra = bridged;
    extra.extend_from_slice(crate::fluid_play::test_mods());
    extra.extend_from_slice(crate::play_ai::test_mods());
    let hooks = modlist::start_with(only, &extra, &env)?;
    modjar::get().warn_wanted(hooks.jar_resources());
    // 只在启动时调一次；再调（不会发生）就留着第一次的
    let _ = HOOKS.set(Arc::new(hooks));
    Ok(())
}

/// 测试用（`testkit::with_mods`）：子进程里装好模组以后把事件总线放进去，`shared` 取到它（mod-entities design.md D14）。
#[cfg(test)]
pub(crate) fn set_for_test(h: Hooks) {
    let _ = HOOKS.set(Arc::new(h));
}

/// 建好的事件总线；没调过 `load`（测试、工具）时是空的。进世界时交给 `Level` 和 `Mobs`。
pub fn shared() -> Arc<Hooks> {
    HOOKS.get().cloned().unwrap_or_else(Hooks::shared_empty)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::Inventory;
    use sim::player::Player;
    use sim::player::GameMode;

    fn diamonds(n: u8) -> crate::inventory::Stack {
        crate::inventory::Stack::named("diamond", n).unwrap()
    }

    fn scattered(lv: &Level) -> u32 {
        lv.events.iter().filter_map(|e| if let Ev::Scatter { stack, .. } = e { Some(stack.count as u32) } else { None }).sum()
    }

    /// 活着时不掉；死了掉一次，之后再调不再掉（vanilla-parity design.md D3）。
    #[test]
    fn settle_death_once() {
        let mut p = Player::new(glam::DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        let mut inv = Inventory::default();
        let mut lv = Level::new(1);
        inv.items[3] = Some(diamonds(3));
        inv.armor[0] = Some(diamonds(1));
        inv.curios.slots[0] = Some(diamonds(2));
        settle_death(&p, &mut inv, &mut lv);
        assert_eq!(scattered(&lv), 0, "活着不掉");
        p.hurt(sim::vitals::Cause::Magic, f32::MAX);
        assert!(!p.alive());
        settle_death(&p, &mut inv, &mut lv);
        assert_eq!(scattered(&lv), 6, "主栏、盔甲、饰品格都掉");
        assert!(inv.death_dropped && inv.items[3].is_none() && inv.armor[0].is_none() && inv.curios.slots[0].is_none());
        // 死着时又给了东西：不再掉（重生时清掉）
        inv.items[0] = Some(diamonds(1));
        settle_death(&p, &mut inv, &mut lv);
        assert_eq!(scattered(&lv), 6);
        assert!(inv.items[0].is_some());
        // 起点是死的那一刻眼睛下 0.3
        let Some(Ev::Scatter { pos, .. }) = lv.events.first() else { panic!("应有 Scatter") };
        assert!((pos.y - (64.0 + p.eye_height_target() as f64 - 0.3)).abs() < 1e-9, "{pos}");
    }

    /// 旁观者死了也不掉（26.3 `ServerPlayer.die`：`!isSpectator()` 才 `dropAllDeathLoot`）。
    #[test]
    fn spectator_keeps_inventory() {
        let mut p = Player::new(glam::DVec3::ZERO, GameMode::Survival);
        p.hurt(sim::vitals::Cause::Magic, f32::MAX);
        p.mode = GameMode::Spectator;
        let mut inv = Inventory::default();
        inv.items[0] = Some(diamonds(1));
        let mut lv = Level::new(1);
        settle_death(&p, &mut inv, &mut lv);
        assert_eq!(scattered(&lv), 0);
        assert!(inv.items[0].is_some());
    }

    fn throws(lv: &Level) -> Vec<(glam::DVec3, glam::DVec3, u8)> {
        lv.events.iter().filter_map(|e| if let Ev::Throw { pos, vel, stack } = e { Some((*pos, *vel, stack.count)) } else { None }).collect()
    }

    /// 300 个拆成 255 + 45，位置相同，初速度 y 是 0.2、x 和 z 在 [-0.1, 0.1)（vanilla-parity design.md D4）。
    #[test]
    fn spawn_at_splits() {
        let p = Player::new(glam::DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        let mut lv = Level::new(1);
        spawn_at(&p, diamonds(1), 300, 1.05, &mut lv);
        let t = throws(&lv);
        assert_eq!(t.iter().map(|t| t.2).collect::<Vec<_>>(), [255, 45]);
        for (pos, vel, _) in &t {
            assert_eq!(*pos, glam::DVec3::new(0.5, 64.0 + 1.05f32 as f64, 0.5));
            assert_eq!(vel.y, 0.2);
            assert!((-0.1..0.1).contains(&vel.x) && (-0.1..0.1).contains(&vel.z), "{vel}");
        }
    }

    /// 坏数据：超过 64 个掉落物的部分丢掉、写一条警告；`i32::MAX`、`i32::MIN` 不卡、不崩。
    #[test]
    fn spawn_at_limits() {
        let p = Player::new(glam::DVec3::ZERO, GameMode::Survival);
        let mut lv = Level::new(1);
        let log = world::log::Capture::start();
        spawn_at(&p, diamonds(1), SPAWN_SPLIT_MAX * 255, 0.0, &mut lv);
        assert_eq!(throws(&lv).len(), 64);
        assert!(!log.has("多出的"), "正好 64 个不写警告");
        lv.events.clear();
        spawn_at(&p, diamonds(1), i32::MAX, 0.0, &mut lv);
        assert_eq!(throws(&lv).len(), 64);
        assert_eq!(throws(&lv).iter().map(|t| t.2 as i32).sum::<i32>(), 64 * 255);
        assert!(log.has(&format!("多出的 {} 个丢掉", i32::MAX - 64 * 255)));
        lv.events.clear();
        spawn_at(&p, diamonds(1), i32::MIN, 0.0, &mut lv);
        spawn_at(&p, diamonds(1), 0, 0.0, &mut lv);
        assert!(lv.events.is_empty());
    }

    /// 掉出去的顺序：主栏、副手、盔甲（脚到头），再鼠标上、合成格、饰品格（vanilla-parity design.md D3）。
    #[test]
    fn settle_death_order() {
        let mut p = Player::new(glam::DVec3::ZERO, GameMode::Survival);
        p.hurt(sim::vitals::Cause::Magic, f32::MAX);
        let mut inv = Inventory::default();
        inv.curios.slots[0] = Some(diamonds(9));
        inv.craft[0] = Some(diamonds(8));
        inv.carried = Some(diamonds(7));
        inv.armor[3] = Some(diamonds(6));
        inv.armor[0] = Some(diamonds(5));
        inv.offhand = Some(diamonds(4));
        inv.items[35] = Some(diamonds(3));
        inv.items[0] = Some(diamonds(2));
        let mut lv = Level::new(1);
        settle_death(&p, &mut inv, &mut lv);
        let order: Vec<u8> = lv.events.iter().filter_map(|e| if let Ev::Scatter { stack, .. } = e { Some(stack.count) } else { None }).collect();
        assert_eq!(order, [2, 3, 4, 5, 6, 7, 8, 9]);
    }

    /// 死的时候是旁观者：重生后物品栏和选中格整份留着（26.3 `restoreFrom` 在旁观者时 `transferInventoryXpAndScore`）。
    #[test]
    fn spectator_respawn_keeps_inventory() {
        let mut c = crate::camera::Controller::new(glam::DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        c.game.inv.selected = 4;
        c.game.inv.items[2] = Some(diamonds(1));
        c.game.inv.armor[1] = Some(diamonds(1));
        c.game.player.hurt(sim::vitals::Cause::Magic, f32::MAX);
        c.game.player.mode = GameMode::Spectator;
        settle_death(&c.game.player, &mut c.game.inv, &mut c.game.lv);
        c.respawn();
        assert!(c.game.inv.items[2].is_some() && c.game.inv.armor[1].is_some());
        assert_eq!(c.game.inv.selected, 4);
        assert!(!c.game.inv.death_dropped);
    }

    /// 重生：物品栏每一格清空，"掉过了"清掉，选中的格子回到 0（新玩家是新的物品栏；design D3 原来写"不动"，按源码对照改正）。
    #[test]
    fn respawn_clears_inventory() {
        let mut c = crate::camera::Controller::new(glam::DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        c.game.inv.selected = 4;
        c.game.player.hurt(sim::vitals::Cause::Magic, f32::MAX);
        settle_death(&c.game.player, &mut c.game.inv, &mut c.game.lv);
        c.game.inv.items[2] = Some(diamonds(1));
        c.game.inv.offhand = Some(diamonds(1));
        c.game.inv.carried = Some(diamonds(1));
        c.game.inv.craft[1] = Some(diamonds(1));
        c.respawn();
        let inv = &c.game.inv;
        assert!(inv.items.iter().chain(&inv.armor).chain([&inv.offhand, &inv.carried]).chain(&inv.craft).chain(&inv.curios.slots).all(Option::is_none));
        assert!(!inv.death_dropped);
        assert_eq!(inv.selected, 0);
    }
}

// ---------------- mod-interaction-events ----------------

/// 挥手命令（design.md D10）：`lv.events` 里处理器交出的 `Event::Swing` 让手的挥手动画从头开始（照 `LivingEntity.swing`）。
/// 不取走事件。整帧走的时候 `Game::tick` 在取走世界事件之前用同一个判断（`game::bus::swing`），结果经 `Ticked::swing` 交给 camera。
#[cfg(test)]
pub fn swing_cmds(lv: &Level, hands: &mut crate::hand::Hands) {
    // 第一人称只有一套挥手动画（hand.rs），主手副手都让它从头开始
    if let Some(ticks) = ::game::bus::swing(lv) {
        hands.swing.start_for(ticks);
    }
}

