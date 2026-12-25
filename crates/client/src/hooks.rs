//! 模组事件在 client 这边的事：启动时建事件总线，触发 client 里的几个事件（左键、右键、使用物品、玩家每刻），
//! 执行交给玩家的命令（给物品、扣血、着火、药水、提示）。事件和命令的定义在 `sim::hooks`。

use crate::interact::{EditWorld, Sight};
use crate::inventory::Inventory;
use sim::hooks::{Actor, Cancel, Cmd, Event, Hooks};
use sim::level::{Event as Ev, Level};
use sim::player::Player;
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

/// 事件里的玩家：主手、副手、四格盔甲从物品栏拿。
pub fn actor<'a>(p: &'a Player, inv: &Inventory) -> Actor<'a> {
    Actor { player: p, held: inv.selected_stack(), offhand: inv.offhand, armor: inv.armor }
}

/// 在 client 触发一个事件（第 1 层）。交出的命令放进 `lv.events`（`Event::Cmd`），这一刻里由 `drain` 执行。
/// 返回事件是不是被取消了。
pub fn fire<E: Event>(lv: &mut Level, w: &impl EditWorld, ev: &mut E::Of<'_>) -> bool {
    if !lv.hooks.has::<E>() {
        return false;
    }
    let cmds = lv.fire::<E>(&Sight(w), ev);
    lv.events.extend(cmds.into_iter().map(Ev::Cmd));
    ev.cancelled()
}

/// 按顺序执行命令：方块命令（换方块、拆方块、扔物品）交给 `Edits::run`，玩家命令改玩家、物品栏和快捷栏上方的提示。
/// 给的物品放不下的掉在玩家脚下；扣血按魔法伤害；着火取较长的；药水是（效果，刻，等级）。
/// 玩家死着时命令照常执行在他身上；执行任何命令之前、每条扣血之后先 [`settle_death`]，命令看到的是已经掉空的物品栏
/// （vanilla-parity design.md D3）。
pub fn apply(cmds: Vec<Cmd>, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, note: &mut Option<String>) {
    settle_death(p, inv, lv);
    let mut blocks = Vec::new();
    for c in cmds {
        if !c.for_player() {
            blocks.push(c);
            continue;
        }
        // 方块命令和玩家命令按交出的顺序：先把攒着的方块命令做掉
        if !blocks.is_empty() {
            let list = std::mem::take(&mut blocks);
            crate::interact::edit(w, lv, |e| e.run(list));
        }
        match c {
            Cmd::Give(s) => {
                let left = inv.add(s, false);
                if let Some(s) = s.with(left) {
                    lv.events.push(Ev::Pop { pos: p.pos.floor().as_ivec3(), stack: s });
                }
            }
            Cmd::Damage(d) if d > 0.0 => {
                p.hurt_in(&Sight(&*w), sim::vitals::Cause::Magic, d);
                settle_death(p, inv, lv);
            }
            Cmd::Fire(secs) if secs > 0 => p.vitals.fire = p.vitals.fire.max(secs.saturating_mul(20)),
            Cmd::Potion(e, ticks, amp) => p.affect(e, ticks, amp),
            Cmd::Message(m) => *note = Some(m),
            Cmd::SetData { holder: sim::hooks::Holder::Player, key, value } => {
                p.attachments.set_any(key, &*value.0);
            }
            Cmd::InventoryAdd { item, count, or_else } => {
                if !inv.add_count(item, count, p.mode == sim::player::GameMode::Creative) {
                    apply(or_else, p, inv, w, lv, note);
                }
            }
            Cmd::SpawnAtPlayer { item, count, dy } => spawn_at(p, item, count, dy, lv),
            Cmd::RemoveEffect(e) => p.remove_effect(e),
            Cmd::AddEffect(e) => p.add_effect(e),
            Cmd::Freeze(ticks) => p.vitals.frozen = ticks.max(0),
            Cmd::Swing { offhand } => lv.events.push(Ev::Swing { offhand }),
            Cmd::LegacyCarryClear => inv.carry = None,
            Cmd::LegacyCarryPlace => inv.carry_place = inv.carry.is_some(),
            _ => {}
        }
    }
    if !blocks.is_empty() {
        crate::interact::edit(w, lv, |e| e.run(blocks));
    }
}

/// `SpawnAtPlayer` 最多拆成几个掉落物（每个最多 255 个）；规则里写了离谱的数量时不卡死（vanilla-parity design.md D4）。
pub const SPAWN_SPLIT_MAX: i32 = 64;

/// 照 26.3 `Entity.spawnAtLocation(ItemStack, float)`：在玩家坐标加 `(0, dy, 0)` 生成掉落物，初速度 x、z 各在 [-0.1, 0.1)、
/// y 是 0.2（`ItemEntity` 的构造），拾取延迟 10 刻（`fx` 处理 `Throw` 时给）。数量小于等于 0 什么也不做（空的物品）。
/// 一个掉落物最多 255 个，多的拆开，位置相同、初速度各自随机；最多拆 [`SPAWN_SPLIT_MAX`] 个，再多的丢掉、写一条警告。
fn spawn_at(p: &Player, item: sim::item::Stack, count: i32, dy: f32, lv: &mut Level) {
    let pos = p.pos + glam::DVec3::new(0.0, dy as f64, 0.0);
    let mut left = count;
    for _ in 0..SPAWN_SPLIT_MAX {
        if left <= 0 {
            return;
        }
        let n = left.min(255);
        let vx = lv.float() as f64 * 0.2 - 0.1;
        let vz = lv.float() as f64 * 0.2 - 0.1;
        lv.events.push(Ev::Throw { pos, vel: glam::DVec3::new(vx, 0.2, vz), stack: sim::item::Stack { count: n as u8, ..item } });
        left -= n;
    }
    if left > 0 {
        world::log::warn(format!("在玩家身上生成 {} 个 {} 超过上限 {}，多出的 {left} 个丢掉", count, item.name(), SPAWN_SPLIT_MAX * 255));
    }
}

/// 玩家已经死了、物品栏还没掉过时，把物品栏每一格（主栏、盔甲、副手、鼠标上拿着的、合成格、饰品格）取出来，
/// 每一叠交一个 `Event::Scatter` 掉出去，并记下"掉过了"（照 26.3 `ServerPlayer.die` 当场 `dropAllDeathLoot`，
/// openspec 变更 vanilla-parity 的 design.md D3）。活着或已经掉过时什么也不做。旁观者不掉（`die` 里 `!isSpectator()`）。
pub fn settle_death(p: &Player, inv: &mut Inventory, lv: &mut Level) {
    if p.alive() || inv.death_dropped {
        return;
    }
    inv.death_dropped = true;
    if p.mode == sim::player::GameMode::Spectator {
        return;
    }
    let pos = p.pos + glam::DVec3::new(0.0, p.eye_height_target() as f64 - 0.3, 0.0);
    // 顺序照 `Inventory.dropAll`：主栏，再按 `EquipmentSlot` 副手、盔甲（脚到头）；原版不在这里掉的排在最后
    let all = inv.items.iter_mut().chain([&mut inv.offhand]).chain(&mut inv.armor).chain([&mut inv.carried]).chain(&mut inv.craft).chain(&mut inv.curios.slots);
    for stack in all.filter_map(Option::take) {
        lv.events.push(Ev::Scatter { pos, stack });
    }
}

/// 把 `lv.events` 里的命令取出来执行，别的事件留着、顺序不变。
pub fn drain(p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, note: &mut Option<String>) {
    // 玩家受伤、死亡事件交出的命令（mod-entity-ai design.md D9）
    let hurt = p.take_bus_cmds();
    if !hurt.is_empty() {
        apply(hurt, p, inv, w, lv, note);
    }
    // 方块命令执行时引起的事件只会再交出玩家命令（方块命令在 Edits 里就做掉了），所以最多两轮
    while lv.events.iter().any(|e| matches!(e, Ev::Cmd(_))) {
        let mut cmds = Vec::new();
        let mut rest = Vec::with_capacity(lv.events.len());
        for e in std::mem::take(&mut lv.events) {
            match e {
                Ev::Cmd(c) => cmds.push(c),
                e => rest.push(e),
            }
        }
        lv.events = rest;
        apply(cmds, p, inv, w, lv, note);
    }
}

/// 玩家每刻事件：每刻触发一次，死着、睡着时也照常触发（26.3 `ServerPlayer.doTick` 每刻都调 `Player.tick()`，
/// vanilla-parity design.md D2），交出的命令当场执行。`n` 是游戏刻。
pub fn player_tick(n: u64, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, note: &mut Option<String>) {
    if !lv.hooks.has::<sim::hooks::PlayerTick>() {
        return;
    }
    let cmds = {
        let who = actor(p, inv);
        let mut ev = sim::hooks::PlayerTick { actor: &who, tick: n };
        lv.fire::<sim::hooks::PlayerTick>(&Sight(&*w), &mut ev)
    };
    apply(cmds, p, inv, w, lv, note);
}

#[cfg(test)]
mod tests {
    use super::*;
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

/// 右键实体事件（design.md D2、D4）：没人订阅时不建事件、返回 false。返回事件是不是被取消了；交出的命令进 `lv.events`。
pub fn entity_interact(lv: &mut Level, w: &impl EditWorld, p: &Player, inv: &Inventory, target: &sim::mob::Mob) -> bool {
    if !lv.hooks.has::<sim::hooks::EntityInteract>() {
        return false;
    }
    let who = actor(p, inv);
    fire::<sim::hooks::EntityInteract>(lv, w, &mut sim::hooks::EntityInteract { actor: &who, target, cancel: false })
}

/// 挖掘速度事件（design.md D5）：`speed` 是算上工具、效果、水下、离地以后的速度。返回处理器给的新速度；取消了是 None
/// （挖不动）。调用方先判过有人订阅。
#[allow(clippy::too_many_arguments)]
pub fn break_speed(lv: &mut Level, w: &impl EditWorld, p: &Player, inv: &Inventory, state: world::BlockId, pos: glam::IVec3, speed: f32) -> Option<f32> {
    let who = actor(p, inv);
    let mut ev = sim::hooks::BreakSpeed { actor: &who, state, pos, original_speed: speed, new_speed: speed, cancel: false };
    if fire::<sim::hooks::BreakSpeed>(lv, w, &mut ev) {
        return None;
    }
    Some(ev.new_speed)
}

/// 攻击实体事件（design.md D2、D4）：同 [`entity_interact`]。
pub fn attack_entity(lv: &mut Level, w: &impl EditWorld, p: &Player, inv: &Inventory, target: &sim::mob::Mob) -> bool {
    if !lv.hooks.has::<sim::hooks::AttackEntity>() {
        return false;
    }
    let who = actor(p, inv);
    fire::<sim::hooks::AttackEntity>(lv, w, &mut sim::hooks::AttackEntity { actor: &who, target, cancel: false })
}

/// 受伤、死亡、重生事件（design.md D6）：每刻在玩家每刻事件之前调一次。取走 `p.hurts`，经 `sim::hooks::life_events`
/// 按受伤 → 死亡 → 重生触发，交出的命令当场执行。重生时 `Controller::respawn` 已经把旧玩家记进 `life`。
pub fn life_tick(life: &mut sim::hooks::Life, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, note: &mut Option<String>) {
    let hurts = std::mem::take(&mut p.hurts);
    // 受伤时当场触发的事件（受伤前、扣血前、死亡）交出的命令排在前面（mod-entity-ai design.md D9）
    let mut cmds = p.take_bus_cmds();
    cmds.extend({
        let who = actor(p, inv);
        sim::hooks::life_events(lv, &Sight(&*w), life, &who, hurts)
    });
    if !cmds.is_empty() {
        apply(cmds, p, inv, w, lv, note);
    }
    // 命令可能换了手上的东西、附件，做完再同步给下一次受伤用
    p.sync_bus(lv, inv.selected_stack(), inv.offhand, inv.armor);
}

/// 客户端到服务端的消息送达（design.md D12）：每刻在 [`life_tick`] 之后、[`player_tick`] 之前调，经
/// `sim::hooks::deliver_payloads` 按发出的先后交给处理器，交出的命令当场执行。队列空时什么也不做。
pub fn payload_tick(p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, note: &mut Option<String>) {
    let cmds = {
        let who = actor(p, inv);
        sim::hooks::deliver_payloads(lv, &Sight(&*w), &who)
    };
    if !cmds.is_empty() {
        apply(cmds, p, inv, w, lv, note);
    }
}

/// 捡起之前的事件（design.md D7，NeoForge `ItemEntityPickupEvent.Pre`）：返回处理器定的 `can_pickup`。调用方先判过有人订阅。
pub fn pickup_pre(lv: &mut Level, w: &impl EditWorld, p: &Player, inv: &Inventory, stack: crate::inventory::Stack) -> sim::hooks::TriState {
    let who = actor(p, inv);
    let mut ev = sim::hooks::ItemEntityPickupPre { actor: &who, stack, can_pickup: sim::hooks::TriState::Default };
    fire::<sim::hooks::ItemEntityPickupPre>(lv, w, &mut ev);
    ev.can_pickup
}

/// 捡到以后的事件（design.md D7，NeoForge `ItemEntityPickupEvent.Post`）：`current_stack` 是地上剩下的（全捡完时数量 0）。
pub fn pickup_post(lv: &mut Level, w: &impl EditWorld, p: &Player, inv: &Inventory, original_stack: crate::inventory::Stack, current_stack: crate::inventory::Stack) {
    if !lv.hooks.has::<sim::hooks::ItemEntityPickupPost>() {
        return;
    }
    let who = actor(p, inv);
    fire::<sim::hooks::ItemEntityPickupPost>(lv, w, &mut sim::hooks::ItemEntityPickupPost { actor: &who, original_stack, current_stack });
}

/// 挥手命令（design.md D10）：`lv.events` 里处理器交出的 `Event::Swing` 让手的挥手动画从头开始（照 `LivingEntity.swing`）。
/// 不取走事件。camera 每刻在 `fx.level` 取走世界事件之前调。
pub fn swing_cmds(lv: &Level, hands: &mut crate::hand::Hands) {
    // 第一人称只有一套挥手动画（hand.rs），主手副手都让它从头开始
    if lv.events.iter().any(|e| matches!(e, Ev::Swing { .. })) {
        hands.swing.start();
    }
}

/// 把物品丢到世界里（mod-interaction-events design.md D7）：有人订阅就先触发 `ItemToss`，取消了掉落物不出现
/// （物品已经从物品栏拿走，就没了，照 NeoForge `CommonHooks.onPlayerTossEvent`）；没取消或没人订阅照旧 `items.throw`。
/// 处理器交出的命令进 `lv.events`，下一次 `drain` 执行。返回掉落物有没有出现。
pub fn toss(items: &mut crate::entities::World, lv: &mut Level, w: &impl EditWorld, p: &Player, inv: &Inventory, stack: crate::inventory::Stack) -> bool {
    if lv.hooks.has::<sim::hooks::ItemToss>() {
        let who = actor(p, inv);
        if fire::<sim::hooks::ItemToss>(lv, w, &mut sim::hooks::ItemToss { actor: &who, stack, cancel: false }) {
            return false;
        }
    }
    items.throw(p, stack);
    true
}

/// 丢弃键：从主手拿出最多 `n` 个，经 [`toss`] 丢出去。主手是空的返回 false（调用方拿到 true 才挥手）。
pub fn drop_held(items: &mut crate::entities::World, lv: &mut Level, w: &impl EditWorld, p: &Player, inv: &mut Inventory, n: u8) -> bool {
    let Some(st) = inv.take(false, n) else { return false };
    toss(items, lv, w, p, inv, st);
    true
}
