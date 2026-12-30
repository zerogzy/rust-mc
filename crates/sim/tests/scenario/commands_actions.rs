//! 场景测试：`damage`、`ride`、`Passengers`、`rotate`、`swing`、`spectate`、`stopsound`（openspec 变更 commands-entity-actions，
//! specs/commands-entities/spec.md 和 specs/commands-core/spec.md）。
//!
//! 用 `modtest::commandhost::CommandGame`：y < 64 是石头，其余空气，玩家 `Player` 在 (0.5, 64, 0.5)，生存模式。
//! `CommandGame::tick` 不走生物更新，要生物动的地方另外用 `Game::mob_ticks`。文字不翻译，反馈是 `键(参数1, 参数2)`。
//! 要走玩家自己的一刻的（按移动键、按潜行、附着时跟着走）在 `crates/game/tests/scenario/riding.rs`；
//! `stopsound` 真的让声音停下在 `crates/audio/src/stop_tests.rs`，这里看命令推出的事件。
//! 语言键、参数的次序照原版 26.3 `server/commands/{Damage,Ride,Rotate,Swing,Spectate,StopSound}Command`。

use glam::DVec3;
use modtest::commandhost::CommandGame;
use sim::commands::{EntityId, ThingKind};
use sim::level::Event;
use sim::mob::{Kind, Mob, PLAYER};
use sim::player::GameMode;
use sim::vitals::Guard;

// ---------------- 辅助 ----------------

const INVULNERABLE: &str = "commands.damage.invulnerable";
/// 猪的乘客点（`EntityTypes.PIG`）。
const PIG_SEAT: f64 = 0.86875;
/// 牛的乘客点。
const COW_SEAT: f64 = 1.36875;
/// 玩家骑着时脚比坐的地方低多少（`Avatar.DEFAULT_VEHICLE_ATTACHMENT`）。
const PLAYER_HOOK: f64 = 0.6;

fn mob(g: &CommandGame, id: u32) -> &Mob {
    g.host.game.mobs.get(id).unwrap_or_else(|| panic!("没有生物 {id}"))
}

fn mob_mut(g: &mut CommandGame, id: u32) -> &mut Mob {
    g.host.game.mobs.list.iter_mut().find(|m| m.id == id).unwrap_or_else(|| panic!("没有生物 {id}"))
}

fn only_mob(g: &CommandGame, kind: Kind) -> u32 {
    let ids: Vec<u32> = g.host.game.mobs.list.iter().filter(|m| m.kind == kind).map(|m| m.id).collect();
    assert_eq!(ids.len(), 1, "应正好有一只 {kind:?}");
    ids[0]
}

fn thing_pos(g: &CommandGame, kind: ThingKind) -> DVec3 {
    g.commands.things().iter().find(|t| t.kind == kind).unwrap_or_else(|| panic!("没有 {kind:?}")).pos
}

fn health(g: &CommandGame) -> f32 {
    g.host.game.player.vitals.health
}

#[track_caller]
fn close(a: DVec3, b: DVec3) {
    assert!(a.distance(b) < 1e-6, "在 {a}，应在 {b}");
}

/// 玩家的血条、受伤冷却走 `n` 刻。
fn wait(g: &mut CommandGame, n: u32) {
    let t = &mut g.host.game;
    for _ in 0..n {
        t.player.live(&t.world);
    }
}

/// 执行一行打玩家的命令，要成功、返回 1，得到掉了几点血；再等冷却过去。
#[track_caller]
fn lose(g: &mut CommandGame, line: &str) -> f32 {
    assert_eq!(g.host.game.player.vitals.cooldown, 0, "前提：不在受伤冷却里");
    let before = health(g);
    assert_eq!(g.ok(line), 1, "{line}");
    let lost = before - health(g);
    wait(g, 20);
    lost
}

#[track_caller]
fn about(a: f32, b: f32) {
    assert!((a - b).abs() < 1e-4, "是 {a}，应是 {b}");
}

/// 全套钻石甲的护甲值和韧性。引擎里没有钻石甲这件物品（数值平时由 `game::gear` 按身上的算），这里直接写上。
fn diamond(g: &mut CommandGame) {
    g.host.game.player.vitals.guard = Guard { armor: 20.0, toughness: 8.0, ..Default::default() };
}

/// `who` 骑着的那个符不符合 `[cond]`。
fn rides(g: &mut CommandGame, who: &str, cond: &str) -> bool {
    let o = g.run(&format!("execute as {who} on vehicle if entity @s[{cond}]"));
    o.results.iter().any(|r| r.0)
}

/// `execute as <who> on vehicle` 没有结果。
#[track_caller]
fn rides_nothing(g: &mut CommandGame, who: &str) {
    assert!(g.ok(&format!("execute if entity {who}")) >= 1, "前提：{who} 还在");
    let o = g.run(&format!("execute as {who} on vehicle run data get entity @s Pos"));
    assert!(o.error.is_none() && !o.results.iter().any(|r| r.0) && o.feedback.is_empty(), "{who} 还骑着：{o:?}");
}

/// 一只鸡和一头猪，隔着几格；不自然生成别的。
fn chicken_and_pig() -> (CommandGame, u32, u32) {
    let mut g = CommandGame::new();
    g.ok("gamerule spawn_mobs false");
    let pig = g.mob(Kind::Pig, DVec3::new(3.0, 64.0, 3.0));
    let chicken = g.mob(Kind::Chicken, DVec3::new(6.0, 64.0, 3.0));
    (g, chicken, pig)
}

const MOUNT_PIG: &str = "ride @e[type=chicken,limit=1] mount @e[type=pig,limit=1]";

// ---------------- damage ----------------

// commands-entities / damage 命令 / 打生物
#[test]
fn damage_mob() {
    let mut g = CommandGame::new();
    let pig = g.mob(Kind::Pig, DVec3::new(3.0, 64.0, 3.0));
    assert_eq!(mob(&g, pig).health, 10.0, "前提：10 点血");
    let o = g.run("damage @e[type=pig,limit=1] 3");
    assert!(o.error.is_none(), "{:?}", o.error);
    assert_eq!(o.results, [(true, 1)]);
    assert_eq!(o.feedback.iter().map(modtest::commandhost::text).collect::<Vec<_>>(), ["commands.damage.success(3.0, entity.minecraft.pig)"]);
    assert_eq!(mob(&g, pig).health, 7.0);

    assert_eq!(g.fail("damage @e[type=pig,limit=1] 3"), INVULNERABLE);
    assert_eq!(mob(&g, pig).health, 7.0, "冷却里没打着");
}

// commands-entities / damage 命令 / 打玩家
#[test]
fn damage_player() {
    let mut g = CommandGame::new();
    assert_eq!((health(&g), g.host.game.player.vitals.guard.armor), (20.0, 0.0), "前提：满血、没有护甲");
    about(lose(&mut g, "damage @s 5 minecraft:magic"), 5.0);

    g.ok("gamemode creative");
    let before = health(&g);
    assert_eq!(g.fail("damage @s 5 minecraft:magic"), INVULNERABLE);
    assert_eq!(health(&g), before);
    about(lose(&mut g, "damage @s 5 minecraft:out_of_world"), 5.0);
}

// commands-entities / damage 命令 / 打玩家（需求里写的：旁观的玩家、受伤冷却里也打不动）
#[test]
fn damage_player_spectating_or_cooling_down() {
    let mut g = CommandGame::new();
    assert_eq!(g.ok("damage @s 3 minecraft:magic"), 1);
    assert_eq!(g.fail("damage @s 3 minecraft:magic"), INVULNERABLE, "受伤冷却里");
    assert_eq!(health(&g), 17.0);
    wait(&mut g, 20);
    g.ok("gamemode spectator");
    assert_eq!(g.fail("damage @s 3 minecraft:magic"), INVULNERABLE);
    about(lose(&mut g, "damage @s 3 minecraft:out_of_world"), 3.0);
}

// commands-entities / damage 命令 / 谁打的
#[test]
fn damage_by_player() {
    let mut g = CommandGame::new();
    g.ok("gamerule spawn_mobs false");
    let wolf = g.mob(Kind::Wolf, DVec3::new(3.5, 64.0, 0.5));
    assert_eq!((mob(&g, wolf).target, mob(&g, wolf).attacker), (0, 0), "前提：狼没有目标");
    assert_eq!(g.ok("damage @e[type=wolf,limit=1] 1 minecraft:player_attack by @s"), 1);
    assert_eq!(mob(&g, wolf).target, PLAYER, "目标是玩家");
    assert_eq!(g.ok("execute as @e[type=wolf] on attacker if entity @s[type=player]"), 1);

    // 真的来还手
    g.host.game.prey = true;
    for _ in 0..200 {
        g.host.game.mob_ticks(1);
        if !g.host.game.struck.is_empty() {
            break;
        }
    }
    assert_eq!(g.host.game.struck.first().map(|s| s.0), Some(Kind::Wolf), "狼应咬到玩家");
}

// commands-entities / damage 命令 / 从哪里打来的
#[test]
fn damage_from_a_place() {
    let mut g = CommandGame::new();
    let hit = g.mob(Kind::Pig, DVec3::new(0.0, 64.0, 0.0));
    let still = g.mob(Kind::Pig, DVec3::new(20.0, 64.0, 0.0));
    g.commands.add_tag(EntityId::Mob(hit), "hit");
    g.commands.add_tag(EntityId::Mob(still), "still");
    assert_eq!((mob(&g, hit).vel.x, mob(&g, still).vel.x), (0.0, 0.0), "前提：都站着不动");
    assert_eq!(g.ok("damage @e[tag=hit,limit=1] 1 minecraft:mob_attack at 5 64 0"), 1);
    assert!(mob(&g, hit).vel.x < -0.3, "应往 −x 退：{}", mob(&g, hit).vel);
    assert_eq!(g.ok("damage @e[tag=still,limit=1] 1 minecraft:generic"), 1);
    let v = mob(&g, still).vel;
    assert_eq!((v.x, v.z), (0.0, 0.0), "generic 不击退");
    // 写了从哪来也不退
    let other = g.mob(Kind::Pig, DVec3::new(40.0, 64.0, 0.0));
    g.commands.add_tag(EntityId::Mob(other), "other");
    assert_eq!(g.ok("damage @e[tag=other,limit=1] 1 minecraft:generic at 45 64 0"), 1);
    let v = mob(&g, other).vel;
    assert_eq!((v.x, v.z), (0.0, 0.0), "generic 不击退");
}

// commands-entities / damage 命令 / 打掉落物
#[test]
fn damage_item() {
    let mut g = CommandGame::new();
    g.drop_item("stone", 1, DVec3::new(3.0, 64.0, 3.0));
    assert_eq!(g.ok("damage @e[type=item,limit=1] 3"), 1);
    assert_eq!(g.host.drops.len(), 1, "还剩 2 点血");
    assert_eq!(g.ok("data get entity @e[type=item,limit=1] Health"), 2);
    assert_eq!(g.ok("damage @e[type=item,limit=1] 3"), 1);
    assert!(g.host.drops.is_empty(), "掉落物该没了");
}

// commands-entities / damage 命令 / 没有这个种类
#[test]
fn damage_unknown_type() {
    let mut g = CommandGame::new();
    assert_eq!(g.fail("damage @s 1 minecraft:nosuch"), "argument.resource.not_found");
    assert_eq!(health(&g), 20.0);
}

// commands-entities / damage 命令（需求里写的：展示实体、marker、interaction 打不动）
#[test]
fn damage_command_entities() {
    let mut g = CommandGame::new();
    for kind in ["item_display", "block_display", "text_display", "marker", "interaction"] {
        g.ok(&format!("summon {kind} 3 64 3"));
        assert_eq!(g.fail(&format!("damage @e[type={kind},limit=1] 3")), INVULNERABLE, "{kind}");
        assert_eq!(g.ok(&format!("execute if entity @e[type={kind}]")), 1, "{kind} 还在");
    }
}

// ---------------- 伤害种类 ----------------

// commands-entities / 伤害种类 / 护甲
#[test]
fn armor_and_bypass() {
    let mut g = CommandGame::new();
    diamond(&mut g);
    // CombatRules.getDamageAfterAbsorb：20 护甲、8 韧性，10 点剩 3 点
    about(lose(&mut g, "damage @s 10 minecraft:mob_attack"), 3.0);
    about(lose(&mut g, "damage @s 10 minecraft:magic"), 10.0);
}

// commands-entities / 伤害种类 / 难度
#[test]
fn scaled_by_difficulty() {
    let mut g = CommandGame::new();
    g.mob(Kind::Pig, DVec3::new(3.0, 64.0, 3.0));
    g.ok("difficulty hard");
    g.tick(1);
    about(lose(&mut g, "damage @s 4 minecraft:mob_attack by @e[type=pig,limit=1]"), 6.0);
    about(lose(&mut g, "damage @s 4 minecraft:mob_attack"), 4.0);
    // `scaling` 是 always 的不看是谁打的
    about(lose(&mut g, "damage @s 4 minecraft:sonic_boom"), 6.0);
}

// commands-entities / 伤害种类 / 抗火和规则
#[test]
fn fire_resistance_and_rules() {
    let mut g = CommandGame::new();
    about(lose(&mut g, "damage @s 1 minecraft:lava"), 1.0);
    g.ok("effect give @s minecraft:fire_resistance 100");
    assert_eq!(g.fail("damage @s 1 minecraft:lava"), INVULNERABLE);
    g.ok("effect clear @s");
    // 四类伤害各归一条规则管；开着时打得动
    for (rule, ty) in [("fall_damage", "fall"), ("fire_damage", "in_fire"), ("drowning_damage", "drown"), ("freeze_damage", "freeze")] {
        let line = format!("damage @s 1 minecraft:{ty}");
        about(lose(&mut g, &line), 1.0);
        g.ok(&format!("gamerule {rule} false"));
        g.tick(1);
        assert_eq!(g.fail(&line), INVULNERABLE, "{rule} 关着");
        about(lose(&mut g, "damage @s 1 minecraft:generic"), 1.0);
    }
}

// commands-entities / 伤害种类 / 抗火和规则、难度（同一刻里改了规则、难度，接着的 damage 就按新的：原版当场读规则）
#[test]
fn rules_and_difficulty_apply_at_once() {
    let mut g = CommandGame::new();
    g.mob(Kind::Pig, DVec3::new(3.0, 64.0, 3.0));
    g.ok("gamerule fall_damage false");
    let fall = g.run("damage @s 1 minecraft:fall").error.and_then(|e| e.key().map(str::to_string));
    wait(&mut g, 20);
    g.ok("difficulty hard");
    let lost = lose(&mut g, "damage @s 4 minecraft:mob_attack by @e[type=pig,limit=1]");
    assert_eq!((fall.as_deref(), lost), (Some(INVULNERABLE), 6.0));
}

// commands-entities / 伤害种类 / 数据包的种类
#[test]
fn type_from_data_pack() {
    let mut g = CommandGame::new();
    g.write("data/t/damage_type/laser.json", r#"{"message_id":"laser","exhaustion":0.1,"scaling":"never"}"#);
    g.write("data/minecraft/tags/damage_type/bypasses_armor.json", r#"{"values":["t:laser"]}"#);
    g.reopen();
    diamond(&mut g);
    about(lose(&mut g, "damage @s 5 t:laser"), 5.0);
    assert!(g.host.game.player.alive(), "前提：还活着");
    assert_eq!(g.ok("damage @s 100 t:laser"), 1);
    assert!(!g.host.game.player.alive());
    assert_eq!(g.host.game.player.vitals.dead.as_deref(), Some("death.attack.laser"));
}

// commands-entities / 伤害种类 / 重读数据包（`RegistryDataLoader.WORLD_REGISTRIES`：只在打开世界时读，标签照旧重读）
#[test]
fn reload_keeps_damage_types() {
    let json = |message: &str, exhaustion: f32| format!(r#"{{"message_id":"{message}","exhaustion":{exhaustion},"scaling":"never"}}"#);
    let mut g = CommandGame::new();
    g.write("data/t/damage_type/laser.json", &json("laser", 0.0));
    g.write("data/t/damage_type/old.json", &json("old", 0.0));
    g.reopen();
    diamond(&mut g);
    assert!(lose(&mut g, "damage @s 5 t:laser") < 5.0, "前提：护甲减了伤害");
    g.write("data/t/damage_type/laser.json", &json("changed", 1.0));
    g.write("data/t/damage_type/new.json", &json("new", 0.0));
    g.remove("data/t/damage_type/old.json");
    g.write("data/minecraft/tags/damage_type/bypasses_armor.json", r#"{"values":["t:laser"]}"#);
    let unknown = |g: &mut CommandGame, id: &str| g.fail(&format!("damage @s 1 {id}")) == "argument.resource.not_found";
    g.reload();
    // 当场就看：等的那 20 刻里回血也费饥饿
    let (was, tired) = (health(&g), g.host.game.player.vitals.exhaustion);
    assert_eq!(g.ok("damage @s 5 t:laser"), 1);
    about(was - health(&g), 5.0);
    about(g.host.game.player.vitals.exhaustion, tired);
    wait(&mut g, 20);
    lose(&mut g, "damage @s 1 t:old");
    assert!(unknown(&mut g, "t:new"), "新写的还没有");
    g.reopen();
    assert!(unknown(&mut g, "t:old"), "重开以后才没有");
    lose(&mut g, "damage @s 1 t:new");
    g.ok("damage @s 100 t:laser");
    assert_eq!(g.host.game.player.vitals.dead.as_deref(), Some("death.attack.changed"));
}

// commands-entities / 伤害种类 / 重读数据包（`TagLoader.tryBuildTag`：缺了必需条目的标签整个不要，对话框的也一样）
#[test]
fn tags_naming_missing_entries() {
    let mut g = CommandGame::new();
    g.write("data/t/damage_type/laser.json", r#"{"message_id":"laser","exhaustion":0.0,"scaling":"never"}"#);
    g.write("data/t/dialog/a.json", r#"{"type":"notice","title":"a"}"#);
    g.write("data/t/damage_type/bad.json", "{}");
    g.reopen();
    diamond(&mut g);
    // 重读时新写的种类还没有，提到它的标签就载入不了
    g.write("data/t/damage_type/none.json", r#"{"message_id":"none","exhaustion":0.0,"scaling":"never"}"#);
    g.write("data/t/dialog/none.json", r#"{"type":"notice","title":"none"}"#);
    let missing = r#"{"values":["ID","t:none"]}"#;
    let optional = r##"{"values":["ID",{"id":"t:none","required":false}]}"##;
    let nested = r##"{"values":["ID","#t:broken"]}"##;
    for (text, whole) in [(optional, true), (missing, false), (nested, false), (optional, true)] {
        let write = |g: &mut CommandGame, dir: &str, tag: &str, id: &str| {
            g.write(&format!("data/t/tags/{dir}/broken.json"), &missing.replace("ID", id));
            g.write(&format!("data/minecraft/tags/{dir}/{tag}.json"), &text.replace("ID", id));
        };
        write(&mut g, "damage_type", "bypasses_armor", "t:laser");
        write(&mut g, "dialog", "quick_actions", "t:a");
        g.reload();
        let through = |g: &mut CommandGame, id: &str| lose(g, &format!("damage @s 5 {id}")) > 4.9;
        assert_eq!(through(&mut g, "t:laser"), whole, "{text}");
        assert_eq!(through(&mut g, "minecraft:magic"), whole, "原版的成员也跟着没了：{text}");
        assert_eq!(g.commands.dialogs().tagged("minecraft:quick_actions").len(), whole as usize, "{text}");
        g.host.game.player.vitals.health = 20.0;
    }
    // 重读时就写警告，不等到有人受伤。标签名只有这里用，别的测试的警告混不进来
    g.write("data/t/tags/damage_type/warned_at_reload.json", r#"{"values":["t:none"]}"#);
    let log = world::log::Capture::start();
    g.reload();
    assert!(log.has("伤害种类标签 t:warned_at_reload 不加载"), "{:?}", log.lines());
    // 只有伤害种类的：提到引擎不看的原版标签、换掉原版的、提到写坏了的种类
    for (text, laser, magic) in [
        (r##"{"values":["t:laser","#minecraft:is_lightning"]}"##, true, true),
        (r#"{"replace":true,"values":["t:laser"]}"#, true, false),
        (r#"{"values":["t:laser","t:bad"]}"#, false, false),
    ] {
        g.write("data/minecraft/tags/damage_type/bypasses_armor.json", text);
        g.reload();
        assert_eq!(["t:laser", "minecraft:magic"].map(|id| lose(&mut g, &format!("damage @s 5 {id}")) > 4.9), [laser, magic], "{text}");
        g.host.game.player.vitals.health = 20.0;
    }
}

// commands-display / 对话框命令 / 重读数据包（`RegistryDataLoader.WORLD_REGISTRIES`：只在打开世界时读，标签照旧重读）
#[test]
fn reload_keeps_dialogs() {
    let json = |title: &str| format!(r#"{{"type":"notice","title":"{title}"}}"#);
    let mut g = CommandGame::new();
    g.write("data/t/dialog/a.json", &json("first"));
    g.write("data/t/dialog/b.json", &json("b"));
    g.write("data/minecraft/tags/dialog/quick_actions.json", r#"{"values":["t:a"]}"#);
    g.reopen();
    let seen = |g: &CommandGame| {
        let d = g.commands.dialogs();
        let title = d.get("t:a").map(|d| format!("{:?}", d.title));
        (d.names().cloned().collect::<Vec<_>>(), title.unwrap(), d.tagged("minecraft:quick_actions").len())
    };
    let (names, first, _) = seen(&g);
    assert_eq!((names, seen(&g).2), (vec!["t:a".to_string(), "t:b".into()], 1), "前提");
    g.write("data/t/dialog/a.json", &json("second"));
    g.write("data/t/dialog/c.json", &json("c"));
    g.remove("data/t/dialog/b.json");
    g.write("data/minecraft/tags/dialog/quick_actions.json", r#"{"values":["t:a","t:b"]}"#);
    g.reload();
    assert_eq!(seen(&g), (vec!["t:a".into(), "t:b".into()], first.clone(), 2), "对话框不变，标签变了");
    g.reopen();
    let (names, title, _) = seen(&g);
    assert_eq!(names, ["t:a", "t:c"]);
    assert_ne!(title, first);
}

// commands-entities / 伤害种类（需求里写的：bypasses_resistance、bypasses_cooldown、exhaustion）
#[test]
fn other_tags_and_exhaustion() {
    let mut g = CommandGame::new();
    g.write("data/t/damage_type/fast.json", r#"{"message_id":"fast","exhaustion":0.5,"scaling":"never"}"#);
    g.write("data/minecraft/tags/damage_type/bypasses_cooldown.json", r#"{"values":["t:fast"]}"#);
    g.reopen();
    // 冷却里照样整份打
    let (h, e) = (health(&g), g.host.game.player.vitals.exhaustion);
    assert_eq!((g.ok("damage @s 2 t:fast"), g.ok("damage @s 2 t:fast")), (1, 1));
    about(h - health(&g), 4.0);
    about(g.host.game.player.vitals.exhaustion - e, 1.0);
    let pig = g.mob(Kind::Pig, DVec3::new(3.0, 64.0, 3.0));
    assert_eq!((g.ok("damage @e[type=pig,limit=1] 2 t:fast"), g.ok("damage @e[type=pig,limit=1] 2 t:fast")), (1, 1));
    assert_eq!(mob(&g, pig).health, 6.0);
    wait(&mut g, 20);
    // 抗性提升 II 减四成，out_of_world 不减
    g.ok("effect give @s minecraft:resistance 100 1");
    about(lose(&mut g, "damage @s 5 minecraft:generic"), 3.0);
    about(lose(&mut g, "damage @s 5 minecraft:out_of_world"), 5.0);
}

// ---------------- ride ----------------

// commands-entities / 骑着的实体 / 骑上和下来
#[test]
fn mount_and_dismount() {
    let (mut g, chicken, pig) = chicken_and_pig();
    let up = DVec3::Y * PIG_SEAT;
    assert_eq!(g.feedback(MOUNT_PIG), ["commands.ride.mount.success(entity.minecraft.chicken, entity.minecraft.pig)"]);
    g.tick(1);
    close(mob(&g, chicken).pos, mob(&g, pig).pos + up);
    assert!(rides(&mut g, "@e[type=chicken]", "type=pig"));
    assert_eq!(g.ok("execute as @e[type=pig] on passengers if entity @s[type=chicken]"), 1);
    // 猪走到哪跟到哪
    for i in 0..40 {
        if i % 10 == 0 {
            mob_mut(&mut g, pig).pos.x += 1.5;
        }
        g.host.game.mob_ticks(1);
        g.tick(1);
        close(mob(&g, chicken).pos, mob(&g, pig).pos + up);
    }

    // 猪朝南，右手边是西
    let stand = DVec3::new(10.3, 64.0, 3.6);
    let turn = |g: &mut CommandGame| {
        let m = mob_mut(g, pig);
        (m.pos, m.old, m.vel, m.yaw) = (stand, stand, DVec3::ZERO, 0.0);
    };
    turn(&mut g);
    let o = g.run("ride @e[type=chicken,limit=1] dismount");
    assert_eq!((o.error, o.results), (None, vec![(true, 1)]));
    let side = DVec3::new(9.5, 64.0, 3.5);
    close(mob(&g, chicken).pos, side);
    mob_mut(&mut g, pig).pos.x += 5.0;
    g.tick(1);
    close(mob(&g, chicken).pos, side);
    rides_nothing(&mut g, "@e[type=chicken]");
    // 右边堵了去左边
    turn(&mut g);
    g.ok("setblock 9 64 3 stone");
    g.ok(MOUNT_PIG);
    g.ok("ride @e[type=chicken,limit=1] dismount");
    close(mob(&g, chicken).pos, DVec3::new(11.5, 64.0, 3.5));
    // 周围都站不下就在猪顶上，猪高 0.9
    turn(&mut g);
    g.ok("fill 9 64 2 11 65 4 stone");
    g.ok("fill 10 64 3 10 65 3 air");
    g.ok(MOUNT_PIG);
    g.ok("ride @e[type=chicken,limit=1] dismount");
    close(mob(&g, chicken).pos, stand + DVec3::Y * 0.9);
    // 骑上那条的返回值
    assert_eq!(g.ok(MOUNT_PIG), 1);
}

// commands-entities / 骑着的实体 / 展示实体
#[test]
fn display_rides_display() {
    let mut g = CommandGame::new();
    g.ok("summon block_display 0.0 64 0.0");
    g.ok("summon item_display 2.0 64 0.0");
    assert_eq!(g.ok("ride @e[type=item_display,limit=1] mount @e[type=block_display,limit=1]"), 1);
    g.ok("tp @e[type=block_display,limit=1] 5.0 70 5.0");
    let to = DVec3::new(5.0, 70.0, 5.0);
    close(thing_pos(&g, ThingKind::BlockDisplay), to);
    close(thing_pos(&g, ThingKind::ItemDisplay), to);
    g.tick(1);
    close(thing_pos(&g, ThingKind::ItemDisplay), to);

    assert_eq!(g.ok("ride @e[type=item_display,limit=1] dismount"), 1);
    g.ok("summon marker 1.0 64 1.0");
    assert_eq!(g.fail("ride @e[type=item_display,limit=1] mount @e[type=marker,limit=1]"), "commands.ride.mount.failure.generic");
    rides_nothing(&mut g, "@e[type=item_display]");
}

// commands-entities / 骑着的实体 / 骑不上
#[test]
fn mount_failures() {
    let (mut g, _, _) = chicken_and_pig();
    g.mob(Kind::Cow, DVec3::new(9.0, 64.0, 3.0));
    let (chicken, pig, cow) = ("@e[type=chicken,limit=1]", "@e[type=pig,limit=1]", "@e[type=cow,limit=1]");
    g.ok(MOUNT_PIG);
    assert_eq!(g.fail(&format!("ride {chicken} mount {cow}")), "commands.ride.already_riding");
    assert_eq!(g.fail(&format!("ride {pig} mount @s")), "commands.ride.mount.failure.cant_ride_players");
    g.ok(&format!("ride {pig} mount {cow}"));
    assert_eq!(g.fail(&format!("ride {cow} mount {pig}")), "commands.ride.mount.failure.loop");
    // 隔着一层也算
    assert_eq!(g.fail(&format!("ride {cow} mount {chicken}")), "commands.ride.mount.failure.loop");
    assert_eq!(g.fail(&format!("ride {cow} mount {cow}")), "commands.ride.mount.failure.loop");
    assert_eq!(g.fail(&format!("ride {cow} dismount")), "commands.ride.not_riding");
}

// commands-entities / 骑着的实体 / 骑上和下来（需求里写的：好几个乘客、一层套一层、被传送时下来、传送坐骑一起走）
#[test]
fn stacks_and_teleports() {
    let (mut g, chicken, pig) = chicken_and_pig();
    let cow = g.mob(Kind::Cow, DVec3::new(9.0, 64.0, 3.0));
    let second = g.mob(Kind::Sheep, DVec3::new(12.0, 64.0, 3.0));
    g.ok("ride @e[type=pig,limit=1] mount @e[type=cow,limit=1]");
    g.ok(MOUNT_PIG);
    g.ok("ride @e[type=sheep,limit=1] mount @e[type=pig,limit=1]");
    g.ok("tp @e[type=cow,limit=1] 30.0 70 30.0");
    let at = DVec3::new(30.0, 70.0, 30.0);
    let seat = at + DVec3::Y * COW_SEAT;
    close(mob(&g, cow).pos, at);
    close(mob(&g, pig).pos, seat);
    close(mob(&g, chicken).pos, seat + DVec3::Y * PIG_SEAT);
    close(mob(&g, second).pos, seat + DVec3::Y * PIG_SEAT);
    assert_eq!(g.ok("execute as @e[type=pig] on passengers if entity @s"), 2);

    // 传送骑着的：它下来，骑着它的跟着它走
    g.ok("tp @e[type=pig,limit=1] 40.0 70 40.0");
    rides_nothing(&mut g, "@e[type=pig]");
    g.tick(1);
    close(mob(&g, pig).pos, DVec3::new(40.0, 70.0, 40.0));
    close(mob(&g, chicken).pos, DVec3::new(40.0, 70.0 + PIG_SEAT, 40.0));
}

// commands-entities / 骑着的实体 / 坐骑没了
#[test]
fn vehicle_dies() {
    let (mut g, chicken, _) = chicken_and_pig();
    g.ok(MOUNT_PIG);
    g.tick(1);
    assert_eq!(g.ok("kill @e[type=pig]"), 1);
    for _ in 0..20 {
        g.host.game.mob_ticks(1);
        g.tick(1);
    }
    assert!(mob(&g, chicken).alive(), "鸡还在");
    rides_nothing(&mut g, "@e[type=chicken]");
}

// commands-entities / 骑着的实体 / 存和读
#[test]
fn riding_survives_save() {
    let (mut g, _, _) = chicken_and_pig();
    g.mob(Kind::Cow, DVec3::new(9.0, 64.0, 3.0));
    g.ok(MOUNT_PIG);
    g.ok("ride @s mount @e[type=cow,limit=1]");
    g.save_and_load();
    assert!(rides(&mut g, "@e[type=chicken]", "type=pig"));
    assert!(rides(&mut g, "@s", "type=cow"));
    // 不只是记着，还跟着
    let (chicken, pig, cow) = (only_mob(&g, Kind::Chicken), only_mob(&g, Kind::Pig), only_mob(&g, Kind::Cow));
    mob_mut(&mut g, pig).pos.x += 4.0;
    mob_mut(&mut g, cow).pos.x += 4.0;
    g.tick(1);
    close(mob(&g, chicken).pos, mob(&g, pig).pos + DVec3::Y * PIG_SEAT);
    close(g.host.game.player.pos, mob(&g, cow).pos + DVec3::Y * (COW_SEAT - PLAYER_HOOK));
}

// ---------------- Passengers ----------------

const TOWER: &str = r#"0 70 0 {Passengers:[{id:"minecraft:item_display",Tags:["a"]},{id:"minecraft:block_display",Tags:["b"],Passengers:[{id:"minecraft:pig",Tags:["c"]}]}]}"#;

// commands-entities / Passengers / 一起召唤
#[test]
fn summon_with_passengers() {
    let mut g = CommandGame::new();
    assert_eq!(g.ok(&format!("summon interaction {TOWER}")), 1);
    assert_eq!((g.commands.things().len(), g.host.game.mobs.list.len()), (3, 1), "四个实体都在");
    assert!(rides(&mut g, "@e[tag=c]", "tag=b"));
    assert!(rides(&mut g, "@e[tag=b]", "type=interaction"));
    assert!(rides(&mut g, "@e[tag=a]", "type=interaction"));
    rides_nothing(&mut g, "@e[type=interaction]");
}

// commands-entities / Passengers / 一起召唤（坐骑换成 marker）
#[test]
fn marker_takes_no_passengers() {
    let mut g = CommandGame::new();
    assert_eq!(g.ok(&format!("summon marker {TOWER}")), 1);
    assert_eq!(g.commands.things().iter().map(|t| t.kind).collect::<Vec<_>>(), [ThingKind::Marker]);
    assert!(g.host.game.mobs.list.is_empty(), "猪不该在");
}

// commands-entities / Passengers / 读出来
#[test]
fn read_passengers() {
    let mut g = CommandGame::new();
    g.ok(&format!("summon interaction {TOWER}"));
    let f = g.feedback("data get entity @e[type=interaction,limit=1] Passengers[1].Passengers[0].id");
    assert_eq!(f, [r#"commands.data.entity.query(entity.minecraft.interaction, "minecraft:pig")"#]);
    let f = g.feedback("data get entity @e[type=interaction,limit=1] Passengers[0].id");
    assert_eq!(f, [r#"commands.data.entity.query(entity.minecraft.interaction, "minecraft:item_display")"#]);
}

// commands-entities / Passengers / 不认识的一项
#[test]
fn unknown_passengers_are_skipped() {
    let mut g = CommandGame::new();
    assert_eq!(g.ok(r#"summon interaction 0 70 0 {Passengers:[{id:"minecraft:nosuch"},{Tags:["x"]},{id:"minecraft:pig"}]}"#), 1);
    assert_eq!(g.commands.things().iter().map(|t| t.kind).collect::<Vec<_>>(), [ThingKind::Interaction]);
    assert_eq!(g.host.game.mobs.list.iter().map(|m| m.kind).collect::<Vec<_>>(), [Kind::Pig]);
    assert!(rides(&mut g, "@e[type=pig]", "type=interaction"));
}

// commands-entities / Passengers（需求里写的：不含玩家、没有乘客时没有这个键、往里写没有作用）
#[test]
fn passengers_key_edges() {
    let (mut g, _, _) = chicken_and_pig();
    const READ: &str = "data get entity @e[type=pig,limit=1] Passengers";
    const NONE: &str = "arguments.nbtpath.nothing_found";
    assert_eq!(g.fail(READ), NONE, "没有乘客");
    g.ok("ride @s mount @e[type=pig,limit=1]");
    assert_eq!(g.fail(READ), NONE, "玩家不写");
    g.ok("ride @s dismount");

    g.ok(MOUNT_PIG);
    assert_eq!(g.ok(READ), 1, "一项");
    g.run(r#"data merge entity @e[type=pig,limit=1] {Passengers:[{id:"minecraft:cow"},{id:"minecraft:cow"}]}"#);
    assert_eq!(g.ok(READ), 1, "写了没有作用");
    assert_eq!(g.host.game.mobs.list.len(), 2, "没有多出牛来");
    assert!(rides(&mut g, "@e[type=chicken]", "type=pig"));
}

// ---------------- rotate ----------------

// commands-entities / rotate 命令 / 转到
#[test]
fn rotate_to() {
    let mut g = CommandGame::new();
    let at = DVec3::new(3.0, 64.0, 3.0);
    let pig = g.mob(Kind::Pig, at);
    let rot = |g: &CommandGame| (mob(g, pig).yaw, mob(g, pig).pitch);
    let o = g.run("rotate @e[type=pig,limit=1] 90 10");
    assert_eq!(o.results, [(true, 1)], "{:?}", o.error);
    assert_eq!(o.feedback.iter().map(modtest::commandhost::text).collect::<Vec<_>>(), ["commands.rotate.success(entity.minecraft.pig)"]);
    assert_eq!(rot(&g), (90.0, 10.0));
    assert_eq!(g.ok("execute as @e[type=pig] at @s run rotate @s ~15 ~"), 1);
    assert_eq!(rot(&g), (105.0, 10.0));
    assert_eq!(mob(&g, pig).pos, at, "位置不变");
    // `~` 相对的是执行者（玩家，偏航 0），不是目标自己
    g.ok("rotate @e[type=pig,limit=1] ~20 ~");
    assert_eq!(rot(&g), (20.0, 0.0));
    // 俯仰夹在 −90 到 90
    g.ok("rotate @e[type=pig,limit=1] 0 100");
    assert_eq!(rot(&g), (0.0, 90.0));
    g.ok("rotate @e[type=pig,limit=1] 0 -100");
    assert_eq!(rot(&g), (0.0, -90.0));
    // 玩家
    let before = g.host.game.player.pos;
    g.ok("rotate @s 45 30");
    let p = &g.host.game.player;
    assert_eq!((p.y_rot, p.x_rot, p.pos), (45.0, 30.0, before));
}

// commands-entities / rotate 命令 / 朝着
#[test]
fn rotate_facing() {
    let mut g = CommandGame::new();
    g.ok("summon item_display 0.0 64 0.0 {Rotation:[33f,0f]}");
    g.mob(Kind::Pig, DVec3::new(10.0, 64.0, 0.0));
    let yaw = |g: &CommandGame| g.commands.things()[0].yaw;
    let pitch = |g: &CommandGame| g.commands.things()[0].pitch;
    assert_eq!(yaw(&g), 33.0, "前提：先朝着别处");
    assert_eq!(g.ok("rotate @e[type=item_display,limit=1] facing 0.0 64 10.0"), 1);
    about(yaw(&g), 0.0);
    about(pitch(&g), 0.0);
    // 不写看哪就是脚
    for tail in ["", " feet"] {
        g.ok("rotate @e[type=item_display,limit=1] 33 0");
        assert_eq!(g.ok(&format!("rotate @e[type=item_display,limit=1] facing entity @e[type=pig,limit=1]{tail}")), 1);
        about(yaw(&g), -90.0);
        about(pitch(&g), 0.0);
    }
    // 看眼睛要抬头
    g.ok("rotate @e[type=item_display,limit=1] facing entity @e[type=pig,limit=1] eyes");
    about(yaw(&g), -90.0);
    assert!(pitch(&g) < -1.0, "{}", pitch(&g));
    close(g.commands.things()[0].pos, DVec3::new(0.0, 64.0, 0.0));
}

// commands-entities / rotate 命令 / 选了不止一个
#[test]
fn rotate_too_many() {
    let mut g = CommandGame::new();
    for x in [3.0, 6.0] {
        let id = g.mob(Kind::Pig, DVec3::new(x, 64.0, 3.0));
        mob_mut(&mut g, id).yaw = 50.0;
    }
    assert_eq!(g.fail("rotate @e[type=pig] 0 0"), "argument.entity.toomany");
    assert!(g.host.game.mobs.list.iter().all(|m| m.yaw == 50.0), "都不能转");
}

// ---------------- swing ----------------

/// 取出挥手的事件：(副手, 几刻)。
fn swings(g: &mut CommandGame) -> Vec<(bool, u32)> {
    g.events().iter().filter_map(|e| if let Event::Swing { offhand, ticks } = e { Some((*offhand, *ticks)) } else { None }).collect()
}

// commands-entities / swing 命令 / 玩家挥手
#[test]
fn player_swings() {
    let mut g = CommandGame::new();
    assert_eq!(g.ok("swing"), 1);
    // SwingAnimation.DEFAULT：6 刻
    assert_eq!(swings(&mut g), [(false, 6)]);
    assert_eq!(g.ok("swing @s offhand whack 10"), 1);
    assert_eq!(swings(&mut g), [(true, 10)]);
    assert_eq!(g.feedback("swing @s mainhand stab 1"), ["commands.swing.success.single(Player)"]);
    assert_eq!(swings(&mut g), [(false, 1)]);
}

// commands-entities / swing 命令 / 不是活物
#[test]
fn only_living_swing() {
    let mut g = CommandGame::new();
    g.mob(Kind::Pig, DVec3::new(3.0, 64.0, 3.0));
    g.ok("summon marker 5 64 5");
    assert_eq!(g.ok("swing @e[type=!player]"), 1);
    assert_eq!(g.fail("swing @e[type=marker]"), "commands.swing.failed.notliving");
    assert_eq!(swings(&mut g), [], "玩家没挥");
    assert_eq!(g.ok("swing @e"), 2, "玩家和猪");
}

// commands-entities / swing 命令 / 写错的动作
#[test]
fn swing_bad_animation() {
    let mut g = CommandGame::new();
    assert_eq!(g.fail("swing @s mainhand nosuch"), "argument.swing_animation.invalid");
    assert_eq!(g.fail("swing @s mainhand whack 0"), "argument.time.tick_count_too_low");
    assert_eq!(swings(&mut g), []);
}

// ---------------- spectate ----------------

// commands-entities / spectate 命令 / 附上和回来（一路跟着走在 game 的 riding.rs）
#[test]
fn spectate_and_back() {
    let mut g = CommandGame::new();
    let at = DVec3::new(8.0, 64.0, 3.0);
    let pig = g.mob(Kind::Pig, at);
    g.ok("gamemode spectator");
    let o = g.run("spectate @e[type=pig,limit=1]");
    assert_eq!(o.results, [(true, 1)], "{:?}", o.error);
    assert_eq!(o.feedback.iter().map(modtest::commandhost::text).collect::<Vec<_>>(), ["commands.spectate.success.started(entity.minecraft.pig)"]);
    assert_eq!(g.commands.watching().map(|w| w.target), Some(EntityId::Mob(pig)));
    close(g.host.game.player.pos, at);
    let o = g.run("spectate");
    assert_eq!(o.results, [(true, 1)], "{:?}", o.error);
    assert_eq!(o.feedback.iter().map(modtest::commandhost::text).collect::<Vec<_>>(), ["commands.spectate.success.stopped"]);
    assert_eq!(g.commands.watching(), None);
    // 写明玩家
    assert_eq!(g.ok("spectate @e[type=pig,limit=1] @s"), 1);
    assert!(g.commands.watching().is_some());
}

// commands-entities / spectate 命令 / 附不上
#[test]
fn spectate_failures() {
    let mut g = CommandGame::new();
    g.mob(Kind::Pig, DVec3::new(8.0, 64.0, 3.0));
    g.ok("summon marker 5 64 5");
    assert_eq!(g.host.game.player.mode, GameMode::Survival, "前提");
    assert_eq!(g.fail("spectate @e[type=pig,limit=1]"), "commands.spectate.not_spectator");
    g.ok("gamemode spectator");
    assert_eq!(g.fail("spectate @s"), "commands.spectate.self");
    assert_eq!(g.fail("spectate @e[type=marker,limit=1]"), "commands.spectate.cannot_spectate");
    assert_eq!(g.commands.watching(), None);
}

// ---------------- stopsound、playsound ----------------

/// 取出停声音的事件：(类别, 名字)。
fn stops(g: &mut CommandGame) -> Vec<(Option<u8>, Option<String>)> {
    g.events().into_iter().filter_map(|e| if let Event::StopSound { source, name } = e { Some((source, name)) } else { None }).collect()
}

const ANVIL: &str = "minecraft:block.anvil.land";
/// `SoundSource` 里 `block` 排第几。
const BLOCK: u8 = 4;

/// 执行一条 stopsound：返回 1，反馈和推出的事件。
#[track_caller]
fn stopsound(g: &mut CommandGame, line: &str) -> (Vec<String>, Vec<(Option<u8>, Option<String>)>) {
    g.events();
    let o = g.run(line);
    assert_eq!(o.results, [(true, 1)], "{line}：{:?}", o.error);
    (o.feedback.iter().map(modtest::commandhost::text).collect(), stops(g))
}

// commands-core / stopsound 命令 / 停一个声音（真的停了在 audio 的 stop_tests.rs，下面两个一样）
#[test]
fn stop_one_sound() {
    let mut g = CommandGame::new();
    let (say, ev) = stopsound(&mut g, "stopsound @s block minecraft:block.anvil.land");
    assert_eq!(say, ["commands.stopsound.success.source.sound(minecraft:block.anvil.land, block)"]);
    assert_eq!(ev, [(Some(BLOCK), Some(ANVIL.to_string()))]);
    // 只写类别
    let (say, ev) = stopsound(&mut g, "stopsound @s block");
    assert_eq!(say, ["commands.stopsound.success.source.any(block)"]);
    assert_eq!(ev, [(Some(BLOCK), None)]);
}

// commands-core / stopsound 命令 / 不分类别
#[test]
fn stop_sound_in_any_category() {
    let mut g = CommandGame::new();
    let (say, ev) = stopsound(&mut g, "stopsound @s * minecraft:block.anvil.land");
    assert_eq!(say, ["commands.stopsound.success.sourceless.sound(minecraft:block.anvil.land)"]);
    assert_eq!(ev, [(None, Some(ANVIL.to_string()))]);
}

// commands-core / stopsound 命令 / 全停
#[test]
fn stop_all_sounds() {
    let mut g = CommandGame::new();
    let (say, ev) = stopsound(&mut g, "stopsound @s");
    assert_eq!(say, ["commands.stopsound.success.sourceless.any"]);
    assert_eq!(ev, [(None, None)]);
}

// commands-core / stopsound 命令 / 没有这个类别
#[test]
fn stop_unknown_category() {
    let mut g = CommandGame::new();
    assert_eq!(g.fail("stopsound @s nosuch"), "command.unknown.argument");
    assert_eq!(stops(&mut g), []);
}

// commands-core / stopsound 命令（按类别停要 playsound 带上类别：design.md D8）
#[test]
fn playsound_carries_its_category() {
    let mut g = CommandGame::new();
    // 次序照 `SoundSource`
    let all = ["master", "music", "record", "weather", "block", "hostile", "neutral", "player", "ambient", "voice", "ui"];
    let mut lines = vec![(format!("playsound {ANVIL}"), 0)];
    lines.extend(all.iter().enumerate().map(|(i, k)| (format!("playsound {ANVIL} {k} @s"), i as u8)));
    for (line, want) in lines {
        g.events();
        assert_eq!(g.ok(&line), 1);
        let got: Vec<_> = g.events().into_iter().filter_map(|e| if let Event::Play { name, source, .. } = e { Some((name, source)) } else { None }).collect();
        assert_eq!(got, [("block.anvil.land".to_string(), want)], "{line}");
    }
}

// ---------------- kill ----------------

// commands-core / 改世界的命令 / 杀死玩家（26.3 `LivingEntity.kill`：`DamageTypes.GENERIC_KILL`）
#[test]
fn kill_is_not_falling_out_of_the_world() {
    let mut g = CommandGame::new();
    assert_eq!(g.ok("kill @s"), 1);
    assert_eq!(g.host.game.player.vitals.dead.as_deref(), Some("death.attack.genericKill"));
}
