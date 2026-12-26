//! 场景测试：能力 `player-data` 的“驯服的动物记主人”（openspec 变更 player-data，`specs/player-data/spec.md`），只用权威 crate。
//! 别的需求和这条的“存了还认得”要真的存档，在 `crates/client/src/scenario_player_data.rs`。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。甲是 0 号位的 `PLAYER`，乙后进来。
//! 地面整个是石头，动物不会自然生成。

use game::access::EditWorld;
use game::{Action, Game, NoHost, Pointed, Someone};
use glam::DVec3;
use sim::Blocks;
use sim::commands::Me;
use sim::item::{Slot, Stack};
use sim::mob::{Act, Kind, Mob, PLAYER, flag};
use sim::player::{GameMode, Player};
use std::collections::HashMap;
use world::{AIR, BlockId, STONE};

/// y < 64 是石头，改过的格子记在表里。
#[derive(Default)]
struct Flat(HashMap<[i32; 3], BlockId>);

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.get(&[x, y, z]).copied().unwrap_or(if y < 64 { STONE } else { AIR })
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.0.extend(list.iter().copied());
        !list.is_empty()
    }
}

const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);
/// 项圈颜色按染料的顺序编号。
const BLUE: u8 = 11;
const RED: u8 = 14;

fn st(name: &str, n: u8) -> Slot {
    let s = Stack::named(name, n);
    assert!(s.is_some(), "物品表里应有 {name}");
    s
}

/// 甲在 `a`、乙在 `b`，都是生存模式，空着手。返回乙的编号。
fn two(a: DVec3, b: DVec3) -> (Game, Flat, u32) {
    let mut g = Game::new(a, GameMode::Survival);
    g.player.on_ground = true;
    g.spawned = true;
    g.inv = Default::default();
    g.set_me(Me::new("甲", 0x1111_1111_2222_4333_8444_5555_5555_0001));
    let mut s = Someone::new(Me::new("乙", 0x9999_9999_aaaa_4bbb_8ccc_dddd_dddd_0002), GameMode::Survival);
    s.player = Player::new(b, GameMode::Survival);
    s.player.on_ground = true;
    s.spawned = true;
    let yi = g.join(s);
    assert_ne!(yi, PLAYER, "前提：甲是 0 号位的，乙不是");
    (g, Flat::default(), yi)
}

fn tick(g: &mut Game, w: &mut Flat) {
    g.tick_all(w, &mut [] as &mut [(u32, NoHost)]);
}

/// 换到这个人身上做点什么；他得在场。
fn on<R>(g: &mut Game, id: u32, f: impl FnOnce(&mut Game) -> R) -> R {
    g.as_player(id, f).unwrap_or_else(|| panic!("{id} 应在场"))
}

fn uuid(g: &mut Game, id: u32) -> [i32; 4] {
    on(g, id, |g| g.cmd.me.uuid)
}

fn body(g: &Game, id: u32) -> &Player {
    g.body_of(id).unwrap_or_else(|| panic!("{id} 应在场"))
}

fn health(g: &Game, id: u32) -> f32 {
    body(g, id).vitals.health
}

fn mob(g: &Game, id: u32) -> &Mob {
    g.mobs.get(id).unwrap_or_else(|| panic!("{id} 号动物应还在"))
}

/// 动物离这个人多远。
fn gap(g: &Game, mob_id: u32, who: u32) -> f64 {
    mob(g, mob_id).pos.distance(body(g, who).pos)
}

fn sits(g: &Game, id: u32) -> bool {
    mob(g, id).has(flag::SIT)
}

/// 右键点一只动物，手里拿着 `held`。返回手里剩下的。
fn click(g: &mut Game, w: &mut Flat, who: u32, id: u32, held: Slot) -> Slot {
    on(g, who, |g| {
        g.inv.items[g.inv.selected] = held;
        g.act(Action::Interact { entity: Pointed::Mob(id), location: DVec3::ZERO }, w);
        g.inv.items[g.inv.selected].take()
    })
}

/// 空手打一下；前提是真的打中了、没打死。
fn hit(g: &mut Game, w: &mut Flat, who: u32, id: u32) {
    let before = mob(g, id).health;
    on(g, who, |g| g.act(Action::Attack { entity: Pointed::Mob(id) }, w));
    let m = mob(g, id);
    assert!(m.health < before && m.alive(), "前提：挨了一下，没死，血量 {before} → {}", m.health);
}

/// 一只驯服了、站着、满血的成年狼，主人是 `who`。
fn wolf_of(g: &mut Game, who: u32, at: DVec3) -> u32 {
    let owner = uuid(g, who);
    let id = g.mobs.spawn(Kind::Wolf, at, false, false);
    let i = g.mobs.find(id).unwrap();
    let m = &mut g.mobs.list[i];
    m.set(flag::TAME | flag::KEEP, true);
    m.owner = Some(owner);
    m.health = m.max_hp();
    assert!(!sits(g, id), "前提：站着");
    for p in g.ids() {
        assert_eq!(g.mobs.owned_by(mob(g, id), p), p == who, "前提：狼是 {who} 的，不是别人的（{p}）");
    }
    id
}

// player-data / 驯服的动物记主人 / 只听主人的
#[test]
fn 只听主人的() {
    let (mut g, mut w, yi) = two(FEET, FEET + DVec3::X * 2.0);
    let id = g.mobs.spawn(Kind::Wolf, FEET + DVec3::X, false, false);
    assert!(!mob(&g, id).has(flag::TAME) && mob(&g, id).owner.is_none(), "前提：野生的");
    // 一次三分之一，200 次还不成是不可能的
    for _ in 0..200 {
        if mob(&g, id).has(flag::TAME) {
            break;
        }
        assert_eq!(click(&mut g, &mut w, yi, id, st("bone", 1)), None, "前提：骨头喂掉了");
    }
    assert!(mob(&g, id).has(flag::TAME) && sits(&g, id), "前提：驯服了，坐着");
    let who = uuid(&mut g, yi);
    assert_eq!(mob(&g, id).owner, Some(who), "驯服时记下主人是乙");
    assert!(g.mobs.owned_by(mob(&g, id), yi) && !g.mobs.owned_by(mob(&g, id), PLAYER));
    // 驯服了的项圈本来就是红的，甲染成了也看不出来：先由乙染成蓝的
    assert_eq!(mob(&g, id).color, RED, "前提：项圈默认是红的");
    assert_eq!(click(&mut g, &mut w, yi, id, st("blue_dye", 1)), None, "主人染掉一个染料");
    assert_eq!((mob(&g, id).color, sits(&g, id)), (BLUE, true), "主人能染，染的时候不站起来");

    click(&mut g, &mut w, PLAYER, id, None);
    assert!(sits(&g, id), "甲空手点，它不动");
    assert_eq!(click(&mut g, &mut w, PLAYER, id, st("red_dye", 1)), st("red_dye", 1), "甲的染料没用掉");
    assert_eq!((mob(&g, id).color, sits(&g, id)), (BLUE, true), "甲拿红染料点，项圈不变，它也不动");
    click(&mut g, &mut w, yi, id, None);
    assert!(!sits(&g, id), "乙点了以后站起来");
    click(&mut g, &mut w, PLAYER, id, None);
    assert!(!sits(&g, id), "站着的时候甲也叫不动它坐下");
}

// player-data / 驯服的动物记主人（需求正文：没记主人的驯服动物算 0 号位玩家的）
#[test]
fn 没记主人的算零号位的() {
    let (mut g, mut w, yi) = two(FEET, FEET + DVec3::X * 2.0);
    let id = wolf_of(&mut g, PLAYER, FEET + DVec3::X);
    let i = g.mobs.find(id).unwrap();
    g.mobs.list[i].owner = None;
    assert!(g.mobs.owned_by(mob(&g, id), PLAYER) && !g.mobs.owned_by(mob(&g, id), yi));
    click(&mut g, &mut w, yi, id, None);
    assert!(!sits(&g, id), "乙叫不动");
    click(&mut g, &mut w, PLAYER, id, None);
    assert!(sits(&g, id), "甲叫得动");
}

// player-data / 驯服的动物记主人 / 跟着主人
#[test]
fn 跟着主人() {
    let (mut g, mut w, yi) = two(FEET, FEET + DVec3::X * 14.0);
    let id = wolf_of(&mut g, yi, FEET + DVec3::X);
    assert!(gap(&g, id, PLAYER) < 2.0 && gap(&g, id, yi) >= 12.0, "前提：甲在旁边，乙在 12 格外");
    // 到了以后没事会自己溜达，所以看最近的时候
    let mut closest = f64::MAX;
    for _ in 0..200 {
        tick(&mut g, &mut w);
        closest = closest.min(gap(&g, id, yi));
    }
    assert!(body(&g, yi).pos.distance(FEET + DVec3::X * 14.0) < 1.0, "前提：乙没有自己走过来，在 {}", body(&g, yi).pos);
    assert!(closest < 3.0, "狼应到乙身边，最近 {closest:.1} 格");
}

/// 甲的狼或者乙的狼站着，乙离开，甲到了 12 格外，走 200 刻。返回狼有没有跟着谁走。
fn owner_gone(mine: bool) -> bool {
    let (mut g, mut w, yi) = two(FEET, FEET + DVec3::X * 3.0);
    let id = wolf_of(&mut g, if mine { PLAYER } else { yi }, FEET + DVec3::X);
    let owner = mob(&g, id).owner;
    tick(&mut g, &mut w);
    g.leave(yi).expect("前提：乙在场");
    let at = mob(&g, id).pos - DVec3::X * 13.0;
    (g.player.pos, g.player.old_pos) = (at.with_y(64.0), at.with_y(64.0));
    assert!(gap(&g, id, PLAYER) >= 12.0, "前提：甲在 12 格外");
    let mut followed = false;
    for _ in 0..200 {
        let before = mob(&g, id).pos;
        tick(&mut g, &mut w);
        let m = mob(&g, id);
        // 一刻挪出去几格是直接传送到人身边
        followed |= m.doing() == Act::Follow || m.pos.distance(before) > 2.0;
    }
    assert_eq!(mob(&g, id).owner, owner, "主人没变");
    followed
}

// player-data / 驯服的动物记主人 / 主人不在
//
// 站着的狼自己会溜达，可能碰巧往甲那边去，所以看它是不是在“跟着走”，不看离多远。
#[test]
fn 主人不在() {
    assert!(owner_gone(true), "对照：甲自己的狼这时会跟过去");
    assert!(!owner_gone(false), "乙的狼不跟甲走");
}

// player-data / 驯服的动物记主人 / 还手（甲打的那次）
#[test]
fn 还手_别人打的() {
    let (mut g, mut w, yi) = two(FEET, FEET + DVec3::X * 3.0);
    let id = wolf_of(&mut g, yi, FEET + DVec3::X * 1.5);
    tick(&mut g, &mut w);
    hit(&mut g, &mut w, PLAYER, id);
    assert_eq!(mob(&g, id).target, PLAYER, "狼盯上甲");
    // 甲退开几格，看它追不追
    let away = FEET - DVec3::X * 7.0;
    (g.player.pos, g.player.old_pos) = (away, away);
    assert!(gap(&g, id, PLAYER) > 6.0, "前提：够不着甲，得追");
    let mut bitten = false;
    for _ in 0..200 {
        tick(&mut g, &mut w);
        assert_eq!(health(&g, yi), 20.0, "不咬主人");
        if health(&g, PLAYER) < 20.0 {
            bitten = true;
            break;
        }
    }
    assert!(bitten, "应追上甲咬一口，现在离甲 {:.1} 格", gap(&g, id, PLAYER));
    assert!(gap(&g, id, PLAYER) < 3.0, "是追到跟前咬的");
}

// player-data / 驯服的动物记主人 / 还手（乙打的那次）
#[test]
fn 还手_主人打的() {
    let (mut g, mut w, yi) = two(FEET, FEET + DVec3::X * 3.0);
    let id = wolf_of(&mut g, yi, FEET + DVec3::X * 1.5);
    tick(&mut g, &mut w);
    hit(&mut g, &mut w, yi, id);
    for n in 0..200 {
        assert_eq!(mob(&g, id).target, 0, "第 {n} 刻：不该盯上谁");
        tick(&mut g, &mut w);
        assert_eq!((health(&g, yi), health(&g, PLAYER)), (20.0, 20.0), "第 {n} 刻：谁也不咬");
    }
}

/// 甲、乙各有一只狼，乙（`by_yi`）或者甲打了一头牛：打牛的那个人的狼去打牛，另一只不动。
fn help(by_yi: bool) {
    let (mut g, mut w, yi) = two(FEET, FEET + DVec3::X * 4.0);
    let wolves = [wolf_of(&mut g, PLAYER, FEET - DVec3::Z * 2.0), wolf_of(&mut g, yi, FEET + DVec3::new(4.0, 0.0, -2.0))];
    let cow = g.mobs.spawn(Kind::Cow, FEET + DVec3::new(2.0, 0.0, 2.0), false, false);
    tick(&mut g, &mut w);
    assert!(wolves.iter().all(|&m| mob(&g, m).pos.distance(mob(&g, cow).pos) < 8.0), "前提：两只狼离牛一样近");
    let (hitter, helper, idle) = if by_yi { (yi, wolves[1], wolves[0]) } else { (PLAYER, wolves[0], wolves[1]) };
    hit(&mut g, &mut w, hitter, cow);
    let (mut went, mut bitten) = (false, false);
    for n in 0..400 {
        tick(&mut g, &mut w);
        went |= mob(&g, helper).target == cow;
        // 咬死了也算；尸体 20 刻后没了
        bitten |= g.mobs.get(cow).is_none_or(|c| c.attacker == helper);
        let m = mob(&g, idle);
        assert!(m.target == 0 && m.doing() != Act::Fight, "第 {n} 刻：另一只狼不该去打，它在打 {}", m.target);
        if bitten && n >= 60 {
            break;
        }
    }
    assert!(went, "打牛的人的狼应盯上牛");
    assert!(bitten, "应咬到牛");
}

// player-data / 驯服的动物记主人 / 帮主人
#[test]
fn 帮主人() {
    help(false);
}

// player-data / 驯服的动物记主人 / 帮主人（反过来，乙打的）
#[test]
fn 帮主人_乙打的() {
    help(true);
}

// player-data / 驯服的动物记主人 / 主人打起来了
#[test]
fn 主人打起来了() {
    let (mut g, mut w, yi) = two(FEET, FEET + DVec3::X * 2.0);
    let mine = wolf_of(&mut g, PLAYER, FEET - DVec3::Z * 3.0);
    let his = wolf_of(&mut g, yi, FEET + DVec3::new(2.0, 0.0, 3.0));
    tick(&mut g, &mut w);
    g.act(Action::Attack { entity: Pointed::Player(yi) }, &mut w);
    assert!(health(&g, yi) < 20.0, "前提：打中了");
    let (mut on_yi, mut on_jia) = (false, false);
    for _ in 0..100 {
        tick(&mut g, &mut w);
        on_yi |= mob(&g, mine).target == yi;
        on_jia |= mob(&g, his).target == PLAYER;
        assert!(mob(&g, mine).target != PLAYER && mob(&g, his).target != yi, "不咬自己的主人");
    }
    assert!(on_yi && health(&g, PLAYER) < 20.0, "甲的狼盯上乙 {on_yi}");
    assert!(on_jia, "乙的狼盯上甲");
}

// player-data / 驯服的动物记主人 / 不翻旧账
#[test]
fn 不翻旧账() {
    let (mut g, mut w, yi) = two(FEET, FEET + DVec3::X * 2.0);
    let id = wolf_of(&mut g, PLAYER, FEET - DVec3::Z * 3.0);
    let i = g.mobs.find(id).unwrap();
    g.mobs.list[i].set(flag::SIT, true);
    tick(&mut g, &mut w);
    g.act(Action::Attack { entity: Pointed::Player(yi) }, &mut w);
    assert!(health(&g, yi) < 20.0, "前提：打中了");
    for _ in 0..110 {
        tick(&mut g, &mut w);
        assert_eq!(mob(&g, id).target, 0, "前提：坐着的不帮忙");
    }
    click(&mut g, &mut w, PLAYER, id, None);
    assert!(!sits(&g, id), "前提：站起来了");
    for n in 0..200 {
        tick(&mut g, &mut w);
        assert_eq!(mob(&g, id).target, 0, "站起来第 {n} 刻：不该再去咬乙");
    }
}

// player-data / 驯服的动物记主人（需求正文：牧羊只认主人）
#[test]
fn 牧羊杖只叫自己的狗() {
    let (mut g, mut w, yi) = two(FEET, FEET + DVec3::X * 2.0);
    let dogs = [wolf_of(&mut g, PLAYER, FEET + DVec3::Z), wolf_of(&mut g, yi, FEET - DVec3::Z)];
    g.mobs.spawn(Kind::Sheep, FEET + DVec3::X * 6.0, false, false);
    tick(&mut g, &mut w);
    let env = g.mob_env();
    g.mobs.toggle_herding(&env);
    assert_eq!(dogs.map(|d| mob(&g, d).has(flag::HERD)), [true, false], "甲只叫得动自己的狗");
}

// player-data / 驯服的动物记主人（需求正文：命令里的主人是真的主人）
#[test]
fn 命令里的主人() {
    let (mut g, mut w, yi) = two(FEET, FEET + DVec3::X * 2.0);
    let his = wolf_of(&mut g, yi, FEET + DVec3::X);
    g.allow_commands = true;
    let tr = |key: &str, args: &[String]| format!("{key} {}", args.join(" "));
    let u = uuid(&mut g, yi);
    let said = g.command("/data get entity @e[type=wolf,limit=1] Owner", &mut w, &tr);
    assert!(u.iter().all(|p| said[0].0.contains(&p.to_string())), "Owner 应是乙的 {u:?}：{said:?}");
    // 自己的动物找得到主人，别人的找不到
    let owner = "/execute as @e[type=wolf] on owner run tag @s add rmc-test-owner";
    let tagged = |g: &mut Game, w: &mut Flat| {
        g.command(owner, w, &tr);
        !g.command("/tag @s remove rmc-test-owner", w, &tr)[0].0.contains("failed")
    };
    assert!(!tagged(&mut g, &mut w), "乙的狼的主人不是甲");
    // 写进 Owner 就换了主人
    let m = uuid(&mut g, PLAYER);
    g.command(&format!("/data merge entity @e[type=wolf,limit=1] {{Owner:[I;{},{},{},{}]}}", m[0], m[1], m[2], m[3]), &mut w, &tr);
    assert_eq!(mob(&g, his).owner, Some(m), "改成甲的了");
    assert!(tagged(&mut g, &mut w), "对照：甲的狼的主人是甲");
}

// player-data / 驯服的动物记主人 / 猫只吃主人喂的
#[test]
fn 猫只吃主人喂的() {
    let (mut g, mut w, yi) = two(FEET, FEET + DVec3::X * 2.0);
    let owner = uuid(&mut g, yi);
    let id = g.mobs.spawn(Kind::Cat, FEET + DVec3::X, false, false);
    let i = g.mobs.find(id).unwrap();
    let m = &mut g.mobs.list[i];
    m.set(flag::TAME | flag::KEEP, true);
    // 刚生过：吃了也不求偶，剩下的只有回血
    (m.owner, m.health, m.age) = (Some(owner), 3.0, 6000);
    let fish = st("cod", 1);
    assert_eq!(click(&mut g, &mut w, PLAYER, id, fish), fish, "甲的鱼没少");
    assert_eq!(mob(&g, id).health, 3.0, "甲喂了不回血");
    assert_eq!(click(&mut g, &mut w, yi, id, fish), None, "乙的鱼吃掉了");
    assert!(mob(&g, id).health > 3.0, "乙喂了回血");
}

/// 乙的两只狼，`feeder` 喂它们，生的小狼是乙的。
fn pup(from_yi: bool) {
    let (mut g, mut w, yi) = two(FEET, FEET + DVec3::X * 3.0);
    let feeder = if from_yi { yi } else { PLAYER };
    let parents = [wolf_of(&mut g, yi, FEET + DVec3::X), wolf_of(&mut g, yi, FEET + DVec3::X * 2.0)];
    tick(&mut g, &mut w);
    for id in parents {
        assert_eq!(click(&mut g, &mut w, feeder, id, st("beef", 1)), None, "前提：吃了");
        assert!(mob(&g, id).love > 0, "前提：满血的喂了就求偶");
    }
    let mut baby = None;
    for _ in 0..400 {
        tick(&mut g, &mut w);
        baby = g.mobs.list.iter().find(|m| !parents.contains(&m.id)).map(|m| m.id);
        if baby.is_some() {
            break;
        }
    }
    let id = baby.expect("应生了一只");
    assert!(mob(&g, id).kind == Kind::Wolf && mob(&g, id).baby(), "前提：是小狼");
    assert!(mob(&g, id).has(flag::TAME), "生下来就是驯服的");
    let who = uuid(&mut g, yi);
    assert_eq!(mob(&g, id).owner, Some(who), "小狼是乙的");
    assert!(g.mobs.owned_by(mob(&g, id), yi) && !g.mobs.owned_by(mob(&g, id), PLAYER));
    let was = sits(&g, id);
    click(&mut g, &mut w, PLAYER, id, None);
    assert_eq!(sits(&g, id), was, "甲叫不动小狼");
    click(&mut g, &mut w, yi, id, None);
    assert_ne!(sits(&g, id), was, "乙叫得动");
}

// player-data / 驯服的动物记主人 / 小狼归谁
#[test]
fn 小狼归谁() {
    pup(true);
}

// player-data / 驯服的动物记主人 / 小狼归谁（甲喂的也归乙，Wolf.getBreedOffspring）
#[test]
fn 小狼归谁_甲喂的() {
    pup(false);
}
