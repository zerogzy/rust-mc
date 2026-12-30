//! 场景测试：玩家的属性改了以后走、跳、摔、够、挖、打、重生变成什么样（openspec 变更 player-attributes，
//! specs/commands-entities/spec.md「玩家的属性」）。只用权威 crate：命令用 `Game::execute`，按键、挖、打用 `Action`，走刻用 `Game::tick`。
//! `attribute` 命令的反馈和 NBT 在 `crates/sim/tests/scenario/commands_attribute.rs`。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。

use game::access::EditWorld;
use game::action::{PlayerAct, Pointed};
use game::interact::{pick, ray, reach};
use game::{Action, Game, NoHost};
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::gamerules::Rule;
use sim::hooks::command::PermissionLevel;
use sim::mob::Kind;
use sim::player::{GameMode, Keys};
use std::collections::HashMap;
use world::{AIR, BlockId, STONE};

// ---------------- 辅助 ----------------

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

/// 生存的玩家站在 (0.5, 64, 0.5)，朝 +z 平视，两手空着；不自然生成生物。
struct Play {
    g: Game,
    w: Flat,
}

impl Play {
    fn new() -> Self {
        let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        g.player.on_ground = true;
        g.spawned = true;
        (g.player.y_rot, g.player.x_rot) = (0.0, 0.0);
        (g.inv.items, g.inv.armor, g.inv.offhand) = ([const { None }; 36], [const { None }; 4], None);
        g.time.speed = 1.0;
        g.time.paused = false;
        assert!(g.lv.game_rules.set(Rule::SPAWN_MOBS, 0));
        Play { g, w: Flat::default() }
    }

    /// 执行一行，要成功。返回值不看。
    #[track_caller]
    fn ok(&mut self, line: &str) {
        let o = self.g.execute(line, PermissionLevel::Gamemasters, &mut self.w);
        assert!(o.error.is_none() && o.results.iter().any(|r| r.0), "{line}：{:?} {:?}", o.error, o.results);
    }

    /// `attribute @s <…>`。
    #[track_caller]
    fn attr(&mut self, rest: &str) {
        self.ok(&format!("attribute @s {rest}"));
    }

    fn tick(&mut self) {
        self.g.tick(&mut self.w, &mut NoHost::default());
    }

    fn ticks(&mut self, n: u32) {
        for _ in 0..n {
            self.tick();
        }
    }

    fn press(&mut self, keys: Keys) {
        self.g.act(Action::PlayerInput { keys, aim: None, shift: keys.shift, look: None }, &mut self.w);
    }

    /// 站着不动，回到原点。
    fn home(&mut self) {
        self.press(Keys::default());
        self.put(DVec3::new(0.5, 64.0, 0.5));
        self.ticks(5);
        assert!(self.g.player.on_ground, "前提：站着");
    }

    /// 静止地放到一个地方。
    fn put(&mut self, at: DVec3) {
        let p = &mut self.g.player;
        (p.pos, p.old_pos, p.delta) = (at, at, DVec3::ZERO);
        p.fall_distance = 0.0;
    }

    /// 从站着开始往前走 20 刻：(一共走多远, 最后一刻走多远)。
    fn walk(&mut self) -> (f64, f64) {
        self.home();
        self.press(Keys { forward: true, ..Default::default() });
        let from = self.g.player.pos;
        self.ticks(19);
        let last = self.g.player.pos;
        self.tick();
        let now = self.g.player.pos;
        assert!(self.g.player.on_ground && !self.g.player.sprinting, "前提：在地上走，没有疾跑");
        (now.distance(from), now.distance(last))
    }

    /// 按一下跳，得到最高离地多少；要在 300 刻里落回地上。
    fn jump(&mut self) -> f64 {
        self.home();
        self.press(Keys { jump: true, ..Default::default() });
        self.tick();
        self.press(Keys::default());
        let mut top = self.g.player.pos.y;
        for _ in 0..300 {
            self.tick();
            top = top.max(self.g.player.pos.y);
            if self.g.player.on_ground {
                return top - 64.0;
            }
        }
        panic!("300 刻没有落地，在 {}", self.g.player.pos);
    }

    /// 满血从 10 格高摔下，得到掉了几点血。
    fn fall(&mut self) -> f32 {
        self.home();
        self.ticks(20);
        self.g.player.vitals.health = 20.0;
        assert_eq!(self.g.player.vitals.cooldown, 0, "前提：不在受伤冷却里");
        self.put(DVec3::new(0.5, 74.0, 0.5));
        self.g.player.on_ground = false;
        for _ in 0..100 {
            self.tick();
            // 落地那一刻就看，不等回血
            if self.g.player.on_ground {
                assert_eq!(self.g.player.pos.y, 64.0);
                return 20.0 - self.g.player.vitals.health;
            }
        }
        panic!("没有落地");
    }

    /// 旁边放一块石头，按住左键挖，挖掉要几刻。
    fn dig(&mut self) -> u32 {
        const AT: IVec3 = IVec3::new(0, 65, 2);
        self.w.0.insert(AT.to_array(), STONE);
        self.home();
        let act = |action| Action::PlayerAction { action, pos: AT, direction: IVec3::NEG_Z };
        assert!(!self.g.act(act(PlayerAct::StartDestroyBlock), &mut self.w).instant);
        for n in 1..=400 {
            self.tick();
            if self.w.block(AT.x, AT.y, AT.z) == AIR {
                self.g.act(act(PlayerAct::AbortDestroyBlock), &mut self.w);
                return n;
            }
        }
        panic!("400 刻没挖掉");
    }

    /// 在正前方放一头猪，离眼睛水平 `gap` 格的是它靠近的那一面；玩家低头看着它身体的中间。
    fn pig_ahead(&mut self, gap: f64) -> u32 {
        let id = self.g.mobs.spawn(Kind::Pig, DVec3::new(0.5, 64.0, 0.5 + gap + 0.45), false, false);
        let p = &mut self.g.player;
        let down = p.eye_height_target() as f64 - 0.45;
        (p.y_rot, p.x_rot) = (0.0, down.atan2(gap + 0.45).to_degrees() as f32);
        id
    }

    /// 准星选中的生物，和客户端一样：从眼睛沿视线、`entity_range` 那么远。
    fn aimed(&self) -> Option<u32> {
        let (eye, dir, range) = ray(&self.g.player, 1.0, self.g.player.entity_range(), None);
        self.g.mobs.pick(eye, dir, range, None).map(|(i, _)| self.g.mobs.list[i].id)
    }

    fn pig_health(&self, id: u32) -> f32 {
        self.g.mobs.get(id).expect("猪没了").health
    }
}

// ---------------- 场景 ----------------

// commands-entities / 玩家的属性 / 生命上限
#[test]
fn 生命上限() {
    let mut p = Play::new();
    assert_eq!(p.g.player.vitals.health, 20.0, "前提：满血");
    p.attr("max_health base set 6");
    assert_eq!(p.g.player.vitals.health, 6.0, "上限变小，血马上跟着压下来");
    p.attr("max_health base set 40");
    assert_eq!((p.g.player.vitals.max_health(), p.g.player.vitals.health), (40.0, 6.0), "上限变大不补血");
    // 吃饱着慢慢回，回到新的上限为止
    let mut n = 0;
    while p.g.player.vitals.health < 40.0 {
        (p.g.player.vitals.food, p.g.player.vitals.saturation) = (20, 20.0);
        p.tick();
        n += 1;
        assert!(n < 1000, "1000 刻没有回满，{} 点血", p.g.player.vitals.health);
    }
    p.ticks(40);
    assert_eq!(p.g.player.vitals.health, 40.0, "不超过上限");
}

// commands-entities / 玩家的属性 / 移动
#[test]
fn 移动() {
    let mut p = Play::new();
    let (far, step) = p.walk();
    assert!(step > 0.1, "前提：走起来了，每刻 {step}");
    p.attr("movement_speed base set 0.2");
    let (far2, step2) = p.walk();
    assert!(far2 > far, "走了 {far2}，原来 {far}");
    // 地上的速度是单精度乘出来的，两倍只差舍入
    assert!((step2 / step - 2.0).abs() < 1e-5, "每刻 {step2}，原来 {step}");
}

// commands-entities / 玩家的属性 / 跳和重力
#[test]
fn 跳和重力() {
    let mut p = Play::new();
    let usual = p.jump();
    assert!((usual - 1.2522).abs() < 1e-3, "前提：平常跳 1.2522 格高，这里 {usual}");
    p.attr("jump_strength base set 0.84");
    let strong = p.jump();
    assert!(strong > usual + 1.0, "跳了 {strong}");
    p.attr("jump_strength base reset");
    assert_eq!(p.jump(), usual, "还原以后和平常一样");
    p.attr("gravity base set 0.04");
    let light = p.jump();
    assert!(light > usual + 0.5, "跳了 {light}");
}

// commands-entities / 玩家的属性 / 跳和重力（`gravity` 是 0 时跳起来不落下）
#[test]
fn 没有重力不落下() {
    let mut p = Play::new();
    p.home();
    p.attr("gravity base set 0");
    p.press(Keys { jump: true, ..Default::default() });
    p.tick();
    p.press(Keys::default());
    let mut y = p.g.player.pos.y;
    assert!(y > 64.0, "前提：跳起来了");
    for i in 0..200 {
        p.tick();
        let now = p.g.player.pos.y;
        assert!(now >= y, "第 {i} 刻往下落：{y} → {now}");
        y = now;
    }
    assert!(y > 66.0 && !p.g.player.on_ground, "停在 {y}");
}

// commands-entities / 玩家的属性 / 摔落
#[test]
fn 摔落() {
    let mut p = Play::new();
    assert_eq!(p.fall(), 7.0);
    p.attr("safe_fall_distance base set 8");
    assert_eq!(p.fall(), 2.0);
    p.attr("safe_fall_distance base reset");
    p.attr("fall_damage_multiplier base set 0");
    assert_eq!(p.fall(), 0.0);
}

// commands-entities / 玩家的属性 / 够得着多远
#[test]
fn 够得着多远() {
    let mut p = Play::new();
    // 眼睛在 (0.5, 65.62, 0.5)，石头靠近的那一面在 z = 8，隔 7.5 格
    let stone = IVec3::new(0, 65, 8);
    p.w.0.insert(stone.to_array(), STONE);
    let seen = |p: &Play| pick(&p.w, &p.g.player, 1.0, None).map(|h| h.pos);
    assert_eq!((reach(&p.g.player), seen(&p)), (4.5, None), "够不着");
    p.attr("block_interaction_range base set 8");
    assert_eq!((reach(&p.g.player), seen(&p)), (8.0, Some(stone)));

    p.w.0.clear();
    let pig = p.pig_ahead(5.0);
    assert_eq!((p.g.player.entity_range(), p.aimed()), (3.0, None), "打不到");
    p.attr("entity_interaction_range base set 6");
    assert_eq!((p.g.player.entity_range(), p.aimed()), (6.0, Some(pig)));
    let before = p.pig_health(pig);
    p.g.act(Action::Attack { entity: Pointed::Mob(pig) }, &mut p.w);
    assert!(p.pig_health(pig) < before, "应打到");
}

// commands-entities / 玩家的属性 / 挖掘和攻击（挖掘）
#[test]
fn 挖掘速度() {
    let usual = Play::new().dig();
    // 硬度 1.5、空手不对口：每刻 1 / 1.5 / 100
    assert!((150..=151).contains(&usual), "前提：空手挖石头 150 刻（单精度累加可能多一刻），这里 {usual}");
    let mut p = Play::new();
    p.attr("block_break_speed base set 2");
    assert_eq!(p.dig(), usual.div_ceil(2), "原来 {usual} 刻");
}

// commands-entities / 玩家的属性 / 挖掘和攻击（攻击）
#[test]
fn 攻击伤害() {
    let mut p = Play::new();
    p.attr("attack_damage base set 5");
    let pig = p.pig_ahead(1.5);
    assert_eq!(p.pig_health(pig), 10.0, "前提：10 点血");
    assert!(p.g.hands_on.attack_strength() >= 5, "前提：空手 5 刻蓄满");
    p.g.act(Action::Attack { entity: Pointed::Mob(pig) }, &mut p.w);
    assert_eq!(p.pig_health(pig), 5.0);
}

/// 逐位比较用：位置、速度、血、摔了多高。
fn bits(p: &Play) -> ([u64; 7], u32) {
    let v = &p.g.player;
    ([v.pos.x, v.pos.y, v.pos.z, v.delta.x, v.delta.y, v.delta.z, v.fall_distance].map(f64::to_bits), v.vitals.health.to_bits())
}

// commands-entities / 玩家的属性 / 没改过
#[test]
fn 加了又去掉和没碰过一样() {
    let (mut a, mut b) = (Play::new(), Play::new());
    let all = [
        "max_health",
        "movement_speed",
        "sneaking_speed",
        "movement_efficiency",
        "jump_strength",
        "gravity",
        "step_height",
        "safe_fall_distance",
        "fall_damage_multiplier",
        "block_break_speed",
        "mining_efficiency",
        "armor",
        "armor_toughness",
        "attack_damage",
        "attack_speed",
    ];
    for name in all {
        a.attr(&format!("{name} modifier add t:a 0.7 add_multiplied_total"));
        a.attr(&format!("{name} modifier add t:b 0.3 add_value"));
        a.attr(&format!("{name} modifier remove t:a"));
        a.attr(&format!("{name} modifier remove t:b"));
    }
    let same = |a: &mut Play, b: &mut Play, what: &str, n: u32| {
        for i in 0..n {
            a.tick();
            b.tick();
            assert_eq!(bits(a), bits(b), "{what}第 {i} 刻：{} 和 {}", a.g.player.pos, b.g.player.pos);
        }
    };
    let both = |a: &mut Play, b: &mut Play, keys: Keys| {
        a.press(keys);
        b.press(keys);
    };
    for p in [&mut a, &mut b] {
        // 一级台阶，走上去要用 step_height
        for x in -1..=1 {
            p.w.0.insert([x, 64, 4], world::reg().default_of("stone_slab").expect("前提：有石台阶"));
        }
        p.g.player.y_rot = 13.0;
    }
    let forward = Keys { forward: true, ..Default::default() };
    both(&mut a, &mut b, forward);
    same(&mut a, &mut b, "走", 40);
    both(&mut a, &mut b, Keys { shift: true, ..forward });
    same(&mut a, &mut b, "潜行", 20);
    both(&mut a, &mut b, Keys { jump: true, ..forward });
    same(&mut a, &mut b, "跳", 40);
    assert!(b.g.player.pos.z > 5.0, "前提：真的走了，在 {}", b.g.player.pos);

    both(&mut a, &mut b, Keys::default());
    for p in [&mut a, &mut b] {
        p.put(DVec3::new(20.5, 74.0, 20.5));
        p.g.player.on_ground = false;
    }
    same(&mut a, &mut b, "摔", 60);
    assert!(b.g.player.vitals.health < 20.0, "前提：摔伤了");

    let dug = (a.dig(), b.dig());
    assert_eq!(dug.0, dug.1, "挖的刻数");
    assert_eq!(bits(&a), bits(&b), "挖完");
}

// commands-entities / 玩家的属性 / 重生
#[test]
fn 重生() {
    let mut p = Play::new();
    p.attr("max_health base set 40");
    p.attr("max_health modifier add t:a 10 add_value");
    assert_eq!(p.g.player.vitals.max_health(), 50.0, "前提：40 + 10");
    p.ok("kill @s");
    assert!(!p.g.player.alive(), "前提：死了");
    p.g.respawn();
    assert!(p.g.ready(&p.w) && p.g.player.alive(), "应已落地");
    assert_eq!((p.g.player.vitals.max_health(), p.g.player.vitals.health), (40.0, 40.0));
    let o = p.g.execute("attribute @s max_health modifier value get t:a", PermissionLevel::Gamemasters, &mut p.w);
    assert_eq!(o.error.as_ref().and_then(|e| e.key()), Some("commands.attribute.failed.no_modifier"));
    p.ticks(20);
    assert_eq!((p.g.player.vitals.max_health(), p.g.player.vitals.health), (40.0, 40.0), "走了几刻以后");
}

// commands-entities / 玩家的属性 / 正文列着的其余几样：潜行、上台阶、水里
#[test]
fn 潜行上台阶和水里() {
    // 蹲着走 40 刻，最后一刻走多远
    let sneak = |v: Option<&str>| {
        let mut p = Play::new();
        if let Some(v) = v {
            p.attr(&format!("sneaking_speed base set {v}"));
        }
        p.press(Keys { forward: true, shift: true, ..Default::default() });
        p.ticks(40);
        p.g.player.pos.z - p.g.player.old_pos.z
    };
    let (was, now) = (sneak(None), sneak(Some("0.6")));
    assert!(was > 0.01 && (now / was - 2.0).abs() < 1e-5, "蹲着一刻走 {was}，改成 0.6 走 {now}");

    // 前面一整格高的墙，step_height 是 1 才走得上去
    let climb = |v: Option<&str>| {
        let mut p = Play::new();
        for x in -2..=2 {
            for z in 3..=30 {
                p.w.0.insert([x, 64, z], STONE);
            }
        }
        if let Some(v) = v {
            p.attr(&format!("step_height base set {v}"));
        }
        p.press(Keys { forward: true, ..Default::default() });
        p.ticks(40);
        p.g.player.pos
    };
    let (was, now) = (climb(None), climb(Some("1")));
    assert!(was.y == 64.0 && was.z < 3.0, "平常被挡住，在 {was}");
    assert!(now.y == 65.0 && now.z > 3.0, "走上去了，在 {now}");

    // 站在水底走
    let wade = |v: Option<&str>| {
        let mut p = Play::new();
        let water = world::reg().default_of("water").expect("前提：有水");
        for x in -2..=2 {
            for z in -2..=40 {
                for y in 64..=67 {
                    p.w.0.insert([x, y, z], water);
                }
            }
        }
        if let Some(v) = v {
            p.attr(&format!("water_movement_efficiency base set {v}"));
        }
        p.press(Keys { forward: true, ..Default::default() });
        p.ticks(40);
        p.g.player.pos.z
    };
    let (was, now) = (wade(None), wade(Some("1")));
    assert!(was > 1.0 && now > was * 1.5, "水里走到 {was}，改成 1 走到 {now}");
}

// commands-entities / 玩家的属性 / 正文列着的其余几样：护甲、击退、憋气、着火时间、伤害吸收的上限
#[test]
fn 受伤憋气和着火() {
    // CombatRules：20 点护甲、0 韧性挨 10 点，剩 10 × (1 − 15/25) = 4
    let mut p = Play::new();
    p.attr("armor base set 20");
    p.ok("damage @s 10 minecraft:mob_attack");
    assert!((p.g.player.vitals.health - 16.0).abs() < 1e-4, "还剩 {}", p.g.player.vitals.health);

    // 爆炸推人：抗性 1 时原地不动
    let blown = |v: Option<&str>| {
        let mut p = Play::new();
        p.attr("max_health base set 1000");
        if let Some(v) = v {
            p.attr(&format!("explosion_knockback_resistance base set {v}"));
        }
        p.g.lv.events.push(sim::level::Event::Explode { pos: DVec3::new(2.5, 64.5, 0.5), power: 2.0, seen: vec![1.0], loud: 4.0, by: 0, own: true });
        p.ticks(3);
        p.g.player.pos.x
    };
    let was = blown(None);
    assert!(was < 0.4, "平常被推开，在 {was}");
    assert_eq!(blown(Some("1")), 0.5);

    // 憋气 100 刻：平常少 100，加成 1023 时几乎不少
    let dive = |v: Option<&str>| {
        let mut p = Play::new();
        let water = world::reg().default_of("water").expect("前提：有水");
        for (x, y, z) in (-2..=2).flat_map(|x| (64..=68).flat_map(move |y| (-2..=2).map(move |z| (x, y, z)))) {
            p.w.0.insert([x, y, z], water);
        }
        if let Some(v) = v {
            p.attr(&format!("oxygen_bonus base set {v}"));
        }
        p.ticks(100);
        p.g.player.vitals.air
    };
    let (was, now) = (dive(None), dive(Some("1023")));
    assert!((195..=205).contains(&was) && now >= 295, "平常剩 {was}，改了剩 {now}");

    // 被闪电点着 160 刻，burning_time 0.5 时 80
    let mut p = Play::new();
    p.attr("burning_time base set 0.5");
    p.g.player.zap(&game::access::Sight(&p.w));
    assert_eq!(p.g.player.vitals.fire, 80);

    // 伤害吸收 II 给 8，上限减 5 后不超过 3
    let mut p = Play::new();
    p.ok("effect give @s absorption 100 1");
    p.tick();
    assert_eq!(p.g.player.vitals.absorption, 8.0, "前提：黄心");
    p.attr("max_absorption modifier add t:a -5 add_value");
    assert_eq!(p.g.player.vitals.absorption, 3.0);
}
