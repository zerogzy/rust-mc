//! 场景测试：村民（openspec 变更 vanilla-extra-villager-mob，specs/vanilla-extra-villager/spec.md），不读官方 jar 和本机文件的。
//!
//! 走 `game::Game` 走刻的那条路：地上的东西、改方块、掷交易都和平常玩一样。交易用临时目录里的数据包。
//!
//! 作息表在官方 jar 里，没有 jar 时村民一直是闲逛。这里不看 12000 刻换成哪种活动，要哪种活动就由 [`Town::live`] 定住，
//! 有没有 jar 结果都一样；世界的时刻同时拨到那种活动该在的时候。

use crate::vanilla_extra::kind;
use game::access::{EditWorld, edit};
use game::{Action, Game, NoHost, Out, Pointed, Show};
use glam::{DVec3, IVec3};
use modtest::{RulesDir, sim};
use sim::Blocks;
use sim::collide::BlockHit;
use sim::commands::{Commands, Me};
use sim::gamerules::Rule;
use sim::hooks::Hooks;
use sim::hooks::command::PermissionLevel;
use sim::item::Stack;
use sim::mob::ai::EntityRef;
use sim::mob::brain_ai::memory as mem;
use sim::mob::brain_ai::{Activity, GlobalPos};
use sim::mob::{Mob, PLAYER, flag};
use sim::player::GameMode;
use sim::trading::{ItemCost, MerchantOffer, MerchantOffers};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use vanilla_extra::villager::gossip::GossipType;
use vanilla_extra::villager::{FARMER, NITWIT, NONE, Villager};
use vanilla_extra::zombie_villager::{PLAINS, PROFESSIONS, TYPES};
use world::biome::{Biomes, Tags};
use world::{AIR, BiomeKey, BlockId, Column, STONE};

// ---------------- 世界 ----------------

/// y < 64 是石头；`biome` = 到处都是哪个群系，None = 没有群系；`shade` = 到处晒不到太阳；
/// `surface` = 地面高度照方块算（在地面上放怪物的要用），不然每一列都算到世界顶上。
#[derive(Default)]
pub(crate) struct Flat {
    cells: HashMap<[i32; 3], BlockId>,
    biome: Option<(Arc<Biomes>, &'static str)>,
    pub(crate) shade: bool,
    pub(crate) surface: bool,
    /// 地面那一层（y = 63）换成这四种，按 x + z 轮着来。
    pub(crate) top: Option<[BlockId; 4]>,
}

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.cells.get(&[x, y, z]).copied().unwrap_or(match self.top {
            Some(top) if y == 63 => top[(x + z).rem_euclid(4) as usize],
            _ if y < 64 => STONE,
            _ => AIR,
        })
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.cells.extend(list.iter().copied());
        !list.is_empty()
    }
    fn light(&self, _: IVec3) -> [u8; 2] {
        [if self.shade { 14 } else { 15 }, 0]
    }
    fn roof(&self, x: i32, z: i32) -> i32 {
        if !self.surface {
            return self.height().end();
        }
        self.cells.iter().filter(|(p, id)| (p[0], p[2]) == (x, z) && **id != AIR).map(|(p, _)| p[1] + 1).fold(64, i32::max)
    }
    /// 从写过的方块拼出这一列：玩家走近时引擎照它把兴趣点对一遍。
    fn column(&self, cx: i32, cz: i32) -> Option<Arc<Column>> {
        let mut col = Column::empty();
        for (&[x, y, z], &id) in self.cells.iter().filter(|(p, _)| (p[0] >> 4, p[2] >> 4) == (cx, cz)) {
            col.set((x & 15) as usize, y, (z & 15) as usize, id);
        }
        Some(Arc::new(col))
    }
    fn biome_at(&self, _: IVec3) -> Option<BiomeKey> {
        self.biome.as_ref().map(|b| BiomeKey::of(b.1))
    }
    fn is_biome(&self, _: IVec3, name: &str) -> Option<bool> {
        self.biome.as_ref().map(|b| b.0.is(BiomeKey::of(b.1), name))
    }
    fn biome_data(&self) -> Option<&Arc<Biomes>> {
        self.biome.as_ref().map(|b| &b.0)
    }
}

/// 到处都是这个群系的平地。
fn land(biome: &'static str) -> Flat {
    let json = r##"{"temperature": 0.8, "downfall": 0.9, "has_precipitation": true, "effects": {"water_color": "#3f76e4"}}"##;
    let biomes = Biomes::from_json(&[(biome, json)], Tags::new()).expect("假群系");
    Flat { biome: Some((Arc::new(biomes), biome)), ..Flat::default() }
}

pub(crate) fn block(name: &str) -> BlockId {
    world::blocks::reg().default_of(name).unwrap_or_else(|| panic!("方块表里应有 {name}"))
}

fn with(id: BlockId, prop: &str, value: &str) -> BlockId {
    let id = world::blocks::reg().with(id, prop, value);
    assert!(world::blocks::reg().is(id, prop, value), "前提：方块有 {prop}={value} 的状态");
    id
}

pub(crate) fn st(name: &str, n: u8) -> Stack {
    Stack::named(name, n).unwrap_or_else(|| panic!("物品表里应有 {name}"))
}

/// 这一格底面的中心。
fn on(p: IVec3) -> DVec3 {
    p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5)
}

pub(crate) const fn at(x: i32, z: i32) -> IVec3 {
    IVec3::new(x, 64, z)
}

fn flat_distance(a: DVec3, b: DVec3) -> f64 {
    (a - b).with_y(0.0).length()
}

// ---------------- 交易的数据包 ----------------

/// 临时的数据包目录，测完删。
pub(crate) struct Pack(PathBuf);

impl Pack {
    /// 农民第一级有三笔、掷两笔；图书管理员每一级两笔，要的小麦是 `级数 × 10 + 1`、`+ 2` 个。
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("rmc-test-{}-{}-villager", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let p = Self(dir);
        p.write("pack.mcmeta", r#"{"pack": {"description": "", "min_format": 107, "max_format": 107}}"#);
        p.level("farmer", 1, &[20, 21, 22]);
        for level in 1..=5 {
            p.level("librarian", level, &[level * 10 + 1, level * 10 + 2]);
        }
        p
    }

    pub(crate) fn write(&self, path: &str, text: &str) {
        let f = self.0.join("test").join(path);
        std::fs::create_dir_all(f.parent().expect("有上一层")).expect("建不了临时目录");
        std::fs::write(f, text).expect("写不了临时文件");
    }

    /// 一种职业的一级：每笔要几个小麦。
    pub(crate) fn level(&self, job: &str, level: i32, wheat: &[i32]) {
        let mut names = Vec::new();
        for n in wheat {
            self.write(
                &format!("data/minecraft/villager_trade/{job}/{level}/w{n}.json"),
                &format!(r#"{{"wants": {{"id": "minecraft:wheat", "count": {n}}}, "gives": {{"id": "minecraft:emerald"}}, "max_uses": 16, "xp": 2, "reputation_discount": 0.05}}"#),
            );
            names.push(format!("\"minecraft:{job}/{level}/w{n}\""));
        }
        self.write(&format!("data/minecraft/trade_set/{job}/level_{level}.json"), &format!(r#"{{"trades": [{}], "amount": 2}}"#, names.join(", ")));
    }
}

impl Drop for Pack {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 20 个小麦换一个绿宝石，名声的折扣 0.05（和 26.3 农民第一级那笔一样）。
pub(crate) fn wheat_offer() -> MerchantOffer {
    MerchantOffer::new(ItemCost::new(st("wheat", 20)), None, st("emerald", 1), 16, 2, 0.05)
}

// ---------------- 一局 ----------------

/// 玩家的 UUID（`Me::new("甲", 1)`）。
pub(crate) const ME: [i32; 4] = [0, 0, 0, 1];
/// 一天里的时刻：早上闲逛、干活、碰头、睡觉（26.3 `villager_schedule` 里各自的一段）。
pub(crate) const MORNING: f64 = 1000.0;
pub(crate) const WORK_TIME: f64 = 3000.0;
const MEET_TIME: f64 = 9000.0;
const NIGHT: f64 = 12500.0;
/// 找工作、找床找得到的时限。`AcquirePoi` 隔 20～40 刻找一次，走十几格用不了 300 刻。
pub(crate) const FIND: u32 = 800;
/// 两个村民碰上再生完的时限。`VillagerMakeLove` 一次 275～325 刻，前面还要在闲逛的几件事里轮到去找对方。
const BREED: u32 = 6000;

pub(crate) struct Town {
    pub(crate) g: Game,
    pub(crate) w: Flat,
    pub(crate) hooks: Arc<Hooks>,
    /// 到现在冒了几颗生气的粒子。
    angry: usize,
    /// 到现在放过的声音。
    heard: Vec<String>,
    pub(crate) _pack: Pack,
    _rules: RulesDir,
}

/// 时刻停在 `day`；玩家站在 24 格外。
pub(crate) fn town(w: Flat, day: f64) -> Town {
    // 和装进全局的那一组一样（`install_test_mods_with`）：实体类记着的菜单编号是那时排的，只装一个模组就对不上
    crate::vanilla_extra::setup();
    let rules = RulesDir::new();
    let m = modtest::Game::new(&[&modtest::TEST_A, &modtest::TEST_B, &vanilla_extra::MOD], rules.path()).expect("前提：启动成功");
    let hooks = m.hooks.clone();
    let mut g = Game::new(DVec3::new(0.5, 64.0, 24.5), GameMode::Survival);
    (g.player.on_ground, g.player.flying, g.spawned) = (true, false, true);
    g.inv = Default::default();
    g.lv.set_hooks(hooks.clone());
    g.mobs.set_hooks(hooks.clone());
    let pack = Pack::new();
    g.cmd.engine = Commands::new(Some(pack.0.clone()), &hooks);
    g.set_me(Me::new("甲", 1));
    g.lv.game_rules.set(Rule::SPAWN_MOBS, 0);
    g.lv.game_rules.set(Rule::ADVANCE_TIME, 0);
    // 闲话隔 1200 刻才传一次（`Villager.gossip`），从 0 刻开始的世界头一分钟不传
    g.lv.time = 2000;
    g.time.set(day);
    Town { g, w, hooks, angry: 0, heard: Vec::new(), _pack: pack, _rules: rules }
}

impl Town {
    pub(crate) fn tick(&mut self) {
        let r = self.g.tick_all(&mut self.w, &mut [] as &mut [(u32, NoHost)]);
        self.angry += r.shows.iter().filter(|s| matches!(s, Show::Particles(c) if c.particle.as_str() == "minecraft:angry_villager")).count();
        self.heard.extend(r.shows.iter().filter_map(|s| if let Show::Sound { sound, .. } = s { Some(sound.clone()) } else { None }));
    }

    /// 走一刻，每个村民都在过 `a` 这种活动。
    pub(crate) fn live(&mut self, a: Activity) {
        let (day, now) = (self.g.time.now() as i64, self.g.lv.time as i64);
        for b in self.g.mobs.list.iter_mut().filter_map(Mob::brain_mut) {
            // 20 刻里只看一次作息表：在外面看掉这一次，这一刻里就不会再换
            b.update_activity_from_schedule(day, now + 2);
            b.set_active_activity_if_possible(a);
        }
        self.tick();
    }

    fn live_for(&mut self, a: Activity, ticks: u32) {
        for _ in 0..ticks {
            self.live(a);
        }
    }

    /// 过到 `done` 为止，返回用了几刻；`limit` 刻还没有就是失败。
    pub(crate) fn until(&mut self, a: Activity, limit: u32, what: &str, done: impl Fn(&Town) -> bool) -> u32 {
        for n in 0..=limit {
            if done(self) {
                return n;
            }
            self.live(a);
        }
        panic!("过了 {limit} 刻还没有：{what}");
    }

    /// 经过引擎放一批方块（兴趣点跟着登记）。
    pub(crate) fn set(&mut self, list: &[(IVec3, BlockId)]) {
        edit(&mut self.w, &mut self.g.lv, |e| list.iter().for_each(|(p, id)| e.set(*p, *id)));
        for (p, id) in list {
            assert_eq!(self.at(*p), *id, "前提：{p} 放上了");
        }
    }

    fn at(&self, p: IVec3) -> BlockId {
        self.w.block(p.x, p.y, p.z)
    }

    /// 床头在 `head`、朝南的床。
    pub(crate) fn bed(&mut self, head: IVec3) {
        let bed = with(block("white_bed"), "facing", "south");
        self.set(&[(head - IVec3::Z, with(bed, "part", "foot")), (head, with(bed, "part", "head"))]);
    }

    /// 床头是不是标着有人。
    pub(crate) fn occupied(&self, head: IVec3) -> bool {
        let id = self.at(head);
        let r = world::blocks::reg();
        assert!(r.is(id, "part", "head"), "{head} 应还是床头");
        r.is(id, "occupied", "true")
    }

    /// 离 `c` 正好 `r` 格的一圈三格高的石墙。
    pub(crate) fn room(&mut self, c: IVec3, r: i32) {
        for x in -r..=r {
            for z in -r..=r {
                if x.abs().max(z.abs()) == r {
                    self.w.cells.extend((0..3).map(|y| ((c + IVec3::new(x, y, z)).to_array(), STONE)));
                }
            }
        }
    }

    /// 放一个成年的无业平原村民。
    pub(crate) fn villager(&mut self, p: IVec3) -> u32 {
        let id = self.g.mobs.spawn(kind("villager"), on(p), false, false);
        self.edit(id, |v| v.finalized = true);
        assert!(!self.mob(id).baby() && self.v(id).profession == NONE, "前提：成年、无业");
        id
    }

    pub(crate) fn mob(&self, id: u32) -> &Mob {
        self.g.mobs.get(id).unwrap_or_else(|| panic!("生物 {id} 还在"))
    }

    pub(crate) fn v(&self, id: u32) -> &Villager {
        self.mob(id).data::<Villager>().expect("村民有自己的字段")
    }

    pub(crate) fn edit(&mut self, id: u32, f: impl FnOnce(&mut Villager)) {
        f(self.g.mobs.get_mut(id).and_then(|m| m.data_mut::<Villager>()).expect("村民有自己的字段"));
    }

    pub(crate) fn villagers(&self) -> Vec<u32> {
        let k = kind("villager");
        self.g.mobs.list.iter().filter(|m| m.kind == k && m.alive()).map(|m| m.id).collect()
    }

    /// 记着的地方：床、工作方块、钟。
    fn place(&self, id: u32, ty: &mem::MemoryModuleType<GlobalPos>) -> Option<IVec3> {
        self.mob(id).brain()?.memory(ty).map(|p| p.pos())
    }

    /// 这个兴趣点还能给几个村民占。
    fn free(&self, p: IVec3) -> u32 {
        assert!(self.g.mobs.poi.type_at(p).is_some(), "前提：{p} 是兴趣点");
        self.g.mobs.poi.free_tickets(p)
    }

    /// 肚子里和包里一共几点食物（`Villager.countFoodPointsInInventory` 加 `foodLevel`）。
    fn food(&self, id: u32) -> i32 {
        let v = self.v(id);
        v.food + v.inventory.food_points()
    }

    fn feed(&mut self, id: u32, bread: u8) {
        self.edit(id, |v| assert_eq!(v.inventory.add(st("bread", bread)), bread, "前提：面包都装下了"));
    }

    fn reputation(&self, id: u32) -> i32 {
        self.v(id).gossips.reputation(ME)
    }

    /// 玩家站到它跟前。
    fn approach(&mut self, id: u32) {
        let p = self.mob(id).pos + DVec3::Z * 1.5;
        (self.g.player.pos, self.g.player.old_pos) = (p, p);
    }

    /// 走到跟前空手右键。
    pub(crate) fn click(&mut self, id: u32) {
        self.approach(id);
        self.g.act(Action::Interact { entity: Pointed::Mob(id), location: DVec3::Y }, &mut self.w);
    }

    /// 走到跟前空手打一下。
    fn punch(&mut self, id: u32) {
        self.approach(id);
        let before = self.mob(id).health;
        self.g.act(Action::Attack { entity: Pointed::Mob(id) }, &mut self.w);
        assert!(self.g.mobs.get(id).is_none_or(|m| m.health < before), "前提：这一下打中了");
    }
}

// ---------------- 村民 ----------------

/// 能力 vanilla-extra-villager / 需求「村民」 / 场景「放一只」
#[test]
fn 放一只() {
    let mut t = town(land("minecraft:desert"), MORNING);
    (t.g.player.pos, t.g.player.old_pos) = (DVec3::new(0.5, 64.0, 0.5), DVec3::new(0.5, 64.0, 0.5));
    t.g.inv.items[0] = Some(st("villager_spawn_egg", 1));
    let ground = IVec3::new(2, 63, 0);
    let hit = BlockHit { pos: ground, normal: IVec3::Y, point: ground.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), inside: false };
    t.g.act(Action::UseItemOn { hit }, &mut t.w);
    let [egg] = t.villagers()[..] else { panic!("刷怪蛋应放出一只村民") };
    t.tick();
    assert_eq!(TYPES[t.v(egg).ty as usize].0, "desert", "沙漠的衣服");
    assert_eq!(t.v(egg).profession, NONE, "没有职业");

    let out = t.g.execute(
        r#"summon minecraft:villager 0.5 64 -2.5 {VillagerData:{type:"minecraft:plains",profession:"minecraft:librarian",level:3}}"#,
        PermissionLevel::Owners,
        &mut t.w,
    );
    assert!(out.error.is_none(), "summon 报错：{:?}", out.error);
    let written: Vec<_> = t.villagers().into_iter().filter(|id| *id != egg).collect();
    let [written] = written[..] else { panic!("应正好多一只：{written:?}") };
    t.tick();
    let v = t.v(written);
    assert_eq!((v.ty, PROFESSIONS[v.profession as usize], v.level), (PLAINS, "librarian", 3), "照写的，不照群系换");

    // 右键要看交易时才掷
    t.click(written);
    for _ in 0..5 {
        t.tick();
    }
    let mut wheat: Vec<i32> = t.v(written).offers.as_ref().expect("右键以后掷了交易").0.iter().map(|o| o.base_cost_a.count()).collect();
    wheat.sort();
    assert_eq!(wheat, [31, 32], "只有第三级的两笔");
}

/// 能力 vanilla-extra-villager / 需求「村民」 / 场景「刷怪蛋点在它身上」
#[test]
fn 刷怪蛋点在它身上() {
    let desert = TYPES.iter().position(|ty| ty.0 == "desert").expect("有沙漠的衣服") as u8;
    let mut t = town(land("minecraft:plains"), MORNING);
    let id = t.villager(at(0, 0));
    t.edit(id, |v| v.ty = desert);
    t.g.inv.items[0] = Some(st("villager_spawn_egg", 64));
    for _ in 0..60 {
        t.approach(id);
        t.g.act(Action::Interact { entity: Pointed::Mob(id), location: DVec3::Y }, &mut t.w);
    }
    t.tick();
    let young: Vec<u32> = t.villagers().into_iter().filter(|v| *v != id).collect();
    assert_eq!(young.len(), 60, "一次一只");
    assert!(young.iter().all(|v| t.mob(*v).baby() && t.v(*v).profession == NONE), "都是小的，没有职业");
    assert!(young.iter().all(|v| [desert, PLAINS].contains(&t.v(*v).ty)), "衣服只有当地的和它的");
    // 各一半：标准差 3.87，放将近四个标准差
    let sandy = young.iter().filter(|v| t.v(**v).ty == desert).count();
    assert!((15..=45).contains(&sandy), "随它的有 {sandy} 个");
}

/// 能力 vanilla-extra-villager / 需求「村民」 / 场景「存盘」
#[test]
fn 存盘() {
    let (bed, job, start) = (at(-3, 0), at(3, 0), at(0, 0));
    let build = || {
        let mut t = town(Flat::default(), MORNING);
        t.room(start, 6);
        t.bed(bed);
        t.set(&[(job, block("composter"))]);
        let id = t.villager(start);
        (t, id)
    };
    let (mut a, id) = build();
    a.until(Activity::IDLE, FIND, "占好床和工作方块", |t| t.place(id, &mem::HOME).is_some() && t.place(id, &mem::JOB_SITE).is_some());
    assert_eq!((a.place(id, &mem::HOME), a.place(id, &mem::JOB_SITE)), (Some(bed), Some(job)), "前提：床和工作方块");
    a.edit(id, |v| {
        (v.profession, v.level, v.xp, v.food) = (FARMER, 2, 30, 7);
        (v.last_restock, v.restocks_today, v.last_gossip_decay) = (1500, 1, 1700);
        v.inventory.add(st("wheat_seeds", 9));
        v.inventory.add(st("bread", 2));
        v.gossips.add(ME, GossipType::Trading, 20);
        v.gossips.add([5, 6, 7, 8], GossipType::MinorNegative, 25);
        // 卖得多涨的价、给老主顾减的价
        let mut o = wheat_offer();
        (o.uses, o.demand, o.special_price_diff) = (3, 8, -1);
        v.offers = Some(MerchantOffers(vec![o]));
    });
    let old = a.v(id).clone();
    let price = |v: &Villager| v.offers.as_ref().expect("有交易").0[0].cost_a_count();
    // 20 + floor(20 × 8 × 0.05) − 1（`MerchantOffer.getModifiedCostCount`）
    assert_eq!(price(&old), 27, "前提：价钱不是原价");
    let saved = a.mob(id).save_ext();

    let (mut b, id) = build();
    let hooks = b.hooks.clone();
    b.g.mobs.get_mut(id).expect("刚放的").load_ext(&saved, &hooks);
    let new = b.v(id);
    assert_eq!((new.ty, new.profession, new.level, new.finalized), (old.ty, old.profession, old.level, old.finalized), "衣服、职业、等级");
    assert_eq!((new.xp, new.food), (30, 7), "经验、食物");
    assert_eq!(new.inventory, old.inventory, "背包");
    assert_eq!(new.gossips, old.gossips, "闲话");
    assert_eq!(new.offers, old.offers, "交易");
    assert_eq!(price(new), 27, "价钱");
    assert_eq!((new.last_restock, new.restocks_today, new.last_gossip_decay), (1500, 1, 1700), "补货和闲话的时刻");
    // 记忆到第一次想事情时才读回来；这一刻里来不及自己去找
    b.live(Activity::IDLE);
    assert_eq!((b.place(id, &mem::HOME), b.place(id, &mem::JOB_SITE)), (Some(bed), Some(job)), "床和工作方块");
}

// ---------------- 找工作 ----------------

/// 能力 vanilla-extra-villager / 需求「找工作」 / 场景「得到职业」
#[test]
fn 得到职业() {
    let mut t = town(Flat::default(), MORNING);
    let job = at(10, 0);
    let first = t.villager(at(0, 0));
    t.set(&[(job, block("composter"))]);
    t.until(Activity::IDLE, FIND, "变成农民", |t| t.v(first).profession == FARMER);
    // `AssignProfessionFromJobSite`：离方块中心 2 格以内才算到
    let d = t.mob(first).pos.distance(on(job));
    assert!(d < 3.0, "走到了堆肥桶旁边，离它 {d}");
    assert_eq!(t.place(first, &mem::JOB_SITE), Some(job));
    assert_eq!(t.free(job), 0, "桶占住了");
    t.click(first);
    for _ in 0..5 {
        t.tick();
    }
    assert_eq!(t.v(first).offers.as_ref().map(|o| o.0.len()), Some(2), "第一级的两笔交易");

    (t.g.player.pos, t.g.player.old_pos) = (DVec3::new(0.5, 64.0, 24.5), DVec3::new(0.5, 64.0, 24.5));
    let second = t.villager(at(7, 0));
    for _ in 0..FIND {
        t.live(Activity::IDLE);
        assert_eq!(t.v(second).profession, NONE, "另一个占不了同一个桶");
        assert_eq!(t.place(second, &mem::JOB_SITE), None);
    }
    assert_eq!((t.v(first).profession, t.place(first, &mem::JOB_SITE)), (FARMER, Some(job)), "桶还是头一个的");
}

/// 能力 vanilla-extra-villager / 需求「找工作」 / 场景「丢了工作方块」
#[test]
fn 丢了工作方块() {
    let mut t = town(Flat::default(), MORNING);
    t.room(at(0, 0), 8);
    let (a, b) = (at(-4, 0), at(4, 0));
    let fresh = t.villager(at(-3, 2));
    t.set(&[(a, block("composter"))]);
    t.until(Activity::IDLE, FIND, "头一个变成农民", |t| t.v(fresh).profession == FARMER);
    let traded = t.villager(at(3, 2));
    t.set(&[(b, block("composter"))]);
    t.until(Activity::IDLE, FIND, "第二个变成农民", |t| t.v(traded).profession == FARMER);
    assert_eq!((t.place(fresh, &mem::JOB_SITE), t.place(traded, &mem::JOB_SITE)), (Some(a), Some(b)), "前提：各有各的桶");
    t.edit(traded, |v| v.xp = 2);
    assert_eq!((t.v(fresh).xp, t.v(fresh).level), (0, 1), "前提：头一个没做过交易");

    t.set(&[(a, AIR), (b, AIR)]);
    // 每刻都查桶还在不在（`ValidateNearbyPoi`、`ResetProfession` 在一直跑的那一组里）
    t.until(Activity::IDLE, 40, "两个都放开了桶", |t| t.place(fresh, &mem::JOB_SITE).is_none() && t.place(traded, &mem::JOB_SITE).is_none());
    t.until(Activity::IDLE, 40, "没做过交易的变回无业", |t| t.v(fresh).profession == NONE);
    t.live_for(Activity::IDLE, 200);
    assert_eq!(t.v(traded).profession, FARMER, "做过交易的还是农民");
    assert_eq!(t.v(fresh).profession, NONE);
}

/// 能力 vanilla-extra-villager / 需求「找工作」 / 场景「傻子」
#[test]
fn 傻子() {
    let mut t = town(Flat::default(), MORNING);
    t.room(at(0, 0), 6);
    let job = at(3, 0);
    let fool = t.villager(at(1, 0));
    t.edit(fool, |v| v.profession = NITWIT);
    t.set(&[(job, block("composter"))]);
    t.live_for(Activity::IDLE, FIND);
    assert_eq!((t.v(fool).profession, t.free(job)), (NITWIT, 1), "不占");
    assert_eq!((t.place(fool, &mem::JOB_SITE), t.place(fool, &mem::POTENTIAL_JOB_SITE)), (None, None));

    assert_eq!(t.v(fool).unhappy, 0, "前提：没在摇头");
    t.click(fool);
    // `AbstractVillager.setUnhappyCounter(40)`
    assert_eq!(t.v(fool).unhappy, 40, "摇头");
    assert_eq!(t.v(fool).trading, None, "没开始交易");
    t.tick();
    assert!(t.g.menu.menu.is_none(), "没打开界面");

    // 对照：同一个桶，无业的占得到
    t.villager(at(1, 0));
    t.until(Activity::IDLE, FIND, "无业的占住同一个桶", |t| t.free(job) == 0);
}

// ---------------- 一天怎么过 ----------------

/// 一间屋子一张床，村民已经睡下。
fn asleep(head: IVec3) -> (Town, u32) {
    let mut t = town(Flat::default(), MORNING);
    t.room(at(0, 0), 7);
    t.bed(head);
    let id = t.villager(at(4, 4));
    t.until(Activity::IDLE, FIND, "认好床", |t| t.place(id, &mem::HOME) == Some(head));
    t.live_for(Activity::IDLE, 40);
    assert!(!t.mob(id).is_sleeping() && !t.occupied(head), "前提：白天不睡");
    t.g.time.set(NIGHT);
    t.until(Activity::REST, FIND, "睡下", |t| t.mob(id).is_sleeping());
    // 床的状态在睡下的这一刻或下一刻写
    t.live(Activity::REST);
    (t, id)
}

/// 能力 vanilla-extra-villager / 需求「一天怎么过」 / 场景「睡一夜」
#[test]
fn 睡一夜() {
    let head = at(-4, -3);
    let (mut t, id) = asleep(head);
    for _ in 0..200 {
        assert_eq!(t.mob(id).sleeping_pos(), Some(head), "一直躺在自己床上");
        assert!(t.occupied(head), "床标成有人");
        let d = flat_distance(t.mob(id).pos, on(head));
        assert!(d < 1.0, "人在床上，离床头 {d}");
        t.live(Activity::REST);
    }
    t.g.time.set(MORNING);
    // `WakeUp` 每刻看一次
    t.until(Activity::IDLE, 5, "起来", |t| !t.mob(id).is_sleeping());
    t.live(Activity::IDLE);
    assert!(!t.occupied(head), "床空出来");
}

/// 能力 vanilla-extra-villager / 需求「一天怎么过」 / 场景「碰头」
#[test]
fn 碰头() {
    let mut t = town(Flat::default(), WORK_TIME);
    let (bell, job) = (at(25, 0), at(0, 0));
    t.set(&[(job, block("composter")), (bell, block("bell"))]);
    let id = t.villager(at(2, 0));
    t.until(Activity::IDLE, FIND, "有工作、知道钟在哪", |t| t.v(id).profession == FARMER && t.place(id, &mem::MEETING_POINT) == Some(bell));
    let away = |t: &Town| flat_distance(t.mob(id).pos, on(bell));
    // 干活时守着自己的桶，走不到钟那边
    t.live_for(Activity::WORK, 400);
    assert!(away(&t) > 12.0, "前提：碰头之前离钟还远：{}", away(&t));
    t.g.time.set(MEET_TIME);
    // 走到 6 格以内（`SetWalkTargetFromBlockMemory`，按所在的方块算，所以中心之间多留一格）
    t.until(Activity::MEET, 1500, "走到钟附近", |t| away(t) <= 7.0);
}

/// 能力 vanilla-extra-villager / 需求「一天怎么过」 / 场景「睡着时挨打」
#[test]
fn 睡着时挨打() {
    let head = at(-4, -3);
    let (mut t, id) = asleep(head);
    assert!(t.mob(id).is_sleeping() && t.occupied(head), "前提：睡着、床有人");
    t.punch(id);
    for _ in 0..2 {
        t.tick();
    }
    assert!(t.mob(id).alive(), "前提：没打死");
    assert!(!t.mob(id).is_sleeping(), "起来了");
    assert!(!t.occupied(head), "床空出来");
}

// ---------------- 逃命 ----------------

/// 能力 vanilla-extra-villager / 需求「逃命」 / 场景「僵尸来了」
#[test]
fn 僵尸来了() {
    let mut t = town(Flat::default(), MORNING);
    let start = on(at(0, 0));
    let id = t.villager(at(0, 0));
    // 不会动的僵尸，停在 9 格外
    let zombie = t.g.mobs.spawn(kind("zombie"), start + DVec3::X * 9.5, false, false);
    t.g.mobs.get_mut(zombie).expect("刚放的").set(flag::NO_AI, true);
    let panicking = |t: &Town| t.mob(id).brain().is_some_and(|b| b.is_active(Activity::PANIC));
    for _ in 0..200 {
        // 闲逛会自己走近，按在原地
        let m = t.g.mobs.get_mut(id).expect("还在");
        (m.pos, m.old) = (start, start);
        t.tick();
        assert!(!panicking(&t), "9 格外照常");
        assert_eq!(t.mob(id).brain().and_then(|b| b.memory(&mem::NEAREST_HOSTILE)), None);
    }

    // 走到 7 格内（`VillagerHostilesSensor`：僵尸 8 格）
    let m = t.g.mobs.get_mut(id).expect("还在");
    (m.pos, m.old) = (start, start);
    let near = start + DVec3::X * 6.5;
    let z = t.g.mobs.get_mut(zombie).expect("还在");
    (z.pos, z.old) = (near, near);
    // 感知 20 刻一次
    let mut waited = 0;
    while !panicking(&t) {
        assert!(waited < 40, "僵尸到了 7 格内，40 刻里应慌起来");
        t.tick();
        waited += 1;
    }
    assert_eq!(t.mob(id).brain().and_then(|b| b.memory(&mem::NEAREST_HOSTILE)), Some(&EntityRef::Mob(zombie)), "怕的是这只僵尸");
    let mut speeds = Vec::new();
    let mut farthest: f64 = 0.0;
    for _ in 0..200 {
        if panicking(&t) {
            speeds.extend(t.mob(id).brain().and_then(|b| b.memory(&mem::WALK_TARGET)).map(|w| w.speed_modifier));
        }
        farthest = farthest.max(flat_distance(t.mob(id).pos, near));
        t.tick();
    }
    assert!(farthest > 9.0, "跑开了，最远离僵尸 {farthest}");
    assert!(speeds.contains(&0.75), "用 0.75 倍速跑：{speeds:?}");
}

/// 能力 vanilla-extra-villager / 需求「逃命」 / 场景「敲钟」
#[test]
fn 敲钟() {
    let mut t = town(Flat::default(), MORNING);
    let (bell, bed) = (at(0, 0), at(20, 8));
    t.set(&[(bell, block("bell"))]);
    t.bed(bed);
    let (near, far) = (t.villager(at(20, 0)), t.villager(at(-40, 0)));
    t.tick();
    t.tick();
    let hiding = |t: &Town, id: u32| t.mob(id).brain().is_some_and(|b| b.is_active(Activity::HIDE));
    assert!(!hiding(&t, near), "前提：敲之前照常");
    // 红石敲一下
    t.set(&[(bell + IVec3::Y, block("redstone_block"))]);
    let mut closest = f64::INFINITY;
    for n in 1..=300 {
        t.tick();
        assert!(!hiding(&t, far), "40 格外的听不见");
        if n >= 3 && n < 295 {
            assert!(hiding(&t, near), "第 {n} 刻应躲着");
        }
        closest = closest.min(flat_distance(t.mob(near).pos, on(bed)));
    }
    assert!(closest <= 3.0, "应躲到床边，最近离床 {closest}");
    for _ in 0..10 {
        t.tick();
    }
    assert!(!hiding(&t, near), "15 秒以后照常");
}

// ---------------- 食物和生小孩 ----------------

/// 能力 vanilla-extra-villager / 需求「食物和生小孩」 / 场景「生一个」
#[test]
fn 生一个() {
    let mut t = town(Flat::default(), MORNING);
    t.room(at(0, 0), 6);
    let beds = [at(-3, -3), at(0, -3), at(3, -3)];
    beds.iter().for_each(|b| t.bed(*b));
    let parents = [t.villager(at(-1, 2)), t.villager(at(1, 2))];
    for p in parents {
        t.feed(p, 3);
        assert_eq!(t.food(p), 12, "前提：3 个面包是 12 点");
    }
    t.until(Activity::IDLE, BREED, "多一个小孩", |t| t.villagers().len() > 2);
    let children: Vec<_> = t.villagers().into_iter().filter(|id| !parents.contains(id)).collect();
    let [child] = children[..] else { panic!("只多一个：{children:?}") };
    assert!(t.mob(child).baby(), "是小孩");
    for p in parents {
        assert_eq!(t.food(p), 0, "各少 12 点食物");
        let age = t.mob(p).age;
        assert!((5999..=6000).contains(&age), "歇 6000 刻：{age}");
    }
    // 小孩的床当场占好：记忆到它第一次想事情才看得到
    t.live(Activity::IDLE);
    let home = t.place(child, &mem::HOME).expect("小孩一出生就有床");
    assert!(beds.contains(&home), "是三张里的一张：{home}");
    assert_eq!(t.free(home), 0, "占住了");
    assert!(parents.iter().all(|p| t.place(*p, &mem::HOME) != Some(home)), "不是爹娘的床");
}

/// 能力 vanilla-extra-villager / 需求「食物和生小孩」 / 场景「没有床」
#[test]
fn 没有床() {
    let mut t = town(Flat::default(), MORNING);
    t.room(at(0, 0), 6);
    let beds = [at(-3, -3), at(3, -3)];
    beds.iter().for_each(|b| t.bed(*b));
    let parents = [t.villager(at(-1, 2)), t.villager(at(1, 2))];
    t.until(Activity::IDLE, FIND, "两张床都占了", |t| parents.iter().all(|p| t.place(*p, &mem::HOME).is_some()));
    assert!(beds.iter().all(|b| t.free(*b) == 0), "前提：没有空床");
    parents.iter().for_each(|p| t.feed(*p, 3));
    assert_eq!(t.angry, 0, "前提：还没生过气");
    // 冒了生气的粒子，说明确实走到了要生的那一步
    t.until(Activity::IDLE, BREED, "冒生气的粒子", |t| t.angry > 0);
    t.live_for(Activity::IDLE, 400);
    assert_eq!(t.villagers(), parents, "不生");
}

/// 能力 vanilla-extra-villager / 需求「食物和生小孩」 / 场景「小孩的衣服」
#[test]
fn 小孩的衣服() {
    let desert = TYPES.iter().position(|ty| ty.0 == "desert").expect("有沙漠的衣服") as u8;
    let mut t = town(land("minecraft:plains"), MORNING);
    (t.g.player.pos, t.g.player.old_pos) = (DVec3::new(0.5, 64.0, 0.5), DVec3::new(0.5, 64.0, 0.5));
    // 60 间小屋，每间一对、三张床；屋子隔开 12 格，自己屋里的床总是最近的
    let mut parents = Vec::new();
    for n in 0..60 {
        let c = at(-54 + 12 * (n % 10), -30 + 12 * (n / 10));
        t.room(c, 3);
        [-2, 0, 2].iter().for_each(|x| t.bed(c + IVec3::new(*x, 0, -1)));
        for (x, ty) in [(-1, desert), (1, PLAINS)] {
            let id = t.villager(c + IVec3::new(x, 0, 1));
            t.edit(id, |v| v.ty = ty);
            t.feed(id, 3);
            parents.push(id);
        }
    }
    t.until(Activity::IDLE, BREED, "每间都生了一个", |t| t.villagers().len() == 180);
    // 刚生的走过一刻，衣服也不再变
    t.live(Activity::IDLE);
    let types: Vec<u8> = t.villagers().into_iter().filter(|id| !parents.contains(id)).map(|id| t.v(id).ty).collect();
    let plains = types.iter().filter(|ty| **ty == PLAINS).count();
    let sandy = types.iter().filter(|ty| **ty == desert).count();
    assert_eq!((types.len(), plains + sandy), (60, 60), "只有当地和爹娘的：{types:?}");
    // 平原 = 1/2 当地 + 1/4 平原那个，60 个里该有 45 个，标准差 3.35，放三个标准差；
    // 全随当地是 60 个，全随爹娘是 30 个，都在外面
    assert!((35..=55).contains(&plains), "平原的有 {plains} 个");
}

// ---------------- 种地 ----------------

/// 一间屋子一个带小麦种子的农民；耕地上一格长好的小麦，`empty` 那格空着。
fn farm(empty: Option<IVec3>) -> (Town, IVec3) {
    let mut t = town(Flat::default(), WORK_TIME);
    t.room(at(0, 0), 5);
    t.set(&[(at(0, 0), block("composter"))]);
    let id = t.villager(at(2, 2));
    t.until(Activity::IDLE, FIND, "变成农民", |t| t.v(id).profession == FARMER);
    t.edit(id, |v| assert_eq!(v.inventory.add(st("wheat_seeds", 8)), 8));
    let crop = at(1, 2);
    let ripe = with(block("wheat"), "age", "7");
    for p in empty.into_iter().chain([crop]) {
        t.w.cells.insert((p - IVec3::Y).to_array(), block("farmland"));
    }
    t.w.cells.insert(crop.to_array(), ripe);
    (t, crop)
}

/// 收、种的时限。农民在几件活里轮着挑，找耕地 40 刻一次。
const HARVEST: u32 = 6000;

/// 能力 vanilla-extra-villager / 需求「种地」 / 场景「收了再种」
#[test]
fn 收了再种() {
    let (mut t, crop) = farm(None);
    // 这个世界没有随机刻，庄稼自己不长也不掉：变回 0 龄只能是收了再种的
    let seedling = with(block("wheat"), "age", "0");
    t.until(Activity::WORK, HARVEST, "长好的小麦被收掉", |t| t.at(crop) != with(block("wheat"), "age", "7"));
    t.until(Activity::WORK, HARVEST, "同一格又种上小麦", |t| t.at(crop) == seedling);
}

/// 能力 vanilla-extra-villager / 需求「种地」 / 场景「规则关着」
#[test]
fn 规则关着() {
    let empty = at(-1, 2);
    let (mut t, crop) = farm(Some(empty));
    let ripe = t.at(crop);
    t.g.lv.game_rules.set(Rule::MOB_GRIEFING, 0);
    for _ in 0..HARVEST {
        t.live(Activity::WORK);
        assert_eq!((t.at(crop), t.at(empty)), (ripe, AIR), "不收也不种");
    }
    // 对照：打开规则，同一个农民会去收、去种
    t.g.lv.game_rules.set(Rule::MOB_GRIEFING, 1);
    t.until(Activity::WORK, HARVEST, "打开规则后庄稼变了", |t| t.at(crop) != ripe && t.at(empty) != AIR);
}

// ---------------- 闲话和名声 ----------------

/// 能力 vanilla-extra-villager / 需求「闲话和名声」 / 场景「打一下」
#[test]
fn 打一下() {
    let mut t = town(Flat::default(), WORK_TIME);
    let id = t.villager(at(0, 0));
    // 有经验的没有工作方块也留着职业
    t.edit(id, |v| {
        (v.profession, v.xp) = (FARMER, 2);
        v.offers = Some(MerchantOffers(vec![wheat_offer()]));
    });
    t.tick();
    let price = |t: &Town| t.v(id).offers.as_ref().expect("有交易").0[0].cost_a_count();
    assert_eq!((t.reputation(id), price(&t), t.angry), (0, 20, 0), "前提：没有闲话，是原价");
    t.punch(id);
    t.tick();
    assert_eq!(t.reputation(id), -25);
    assert!(t.angry > 0, "冒生气的粒子");
    // 打开交易时照名声定价：20 − floor(−25 × 0.05)（`Villager.updateSpecialPrices`）
    t.click(id);
    assert!(t.v(id).trading.is_some(), "前提：在和玩家交易");
    assert_eq!(price(&t), 22, "变贵");
}

/// 能力 vanilla-extra-villager / 需求「闲话和名声」 / 场景「杀一个」
#[test]
fn 杀一个() {
    let mut t = town(Flat::default(), MORNING);
    t.room(at(0, 0), 4);
    let (victim, witness) = (t.villager(at(-1, 0)), t.villager(at(1, 0)));
    // 关在旁边石头屋里的，看不见
    let blind = t.villager(at(0, 8));
    t.room(at(0, 8), 1);
    // 看得见谁 20 刻看一次
    t.live_for(Activity::IDLE, 40);
    assert!([witness, blind].iter().all(|v| t.reputation(*v) == 0), "前提：都没有闲话");
    t.g.mobs.get_mut(victim).expect("还在").health = 0.1;
    t.punch(victim);
    t.tick();
    assert!(t.g.mobs.get(victim).is_none_or(|m| !m.alive()), "前提：打死了");
    assert_eq!(t.reputation(witness), -125, "看见的");
    assert_eq!(t.reputation(blind), 0, "隔着墙的不知道");
}

/// 能力 vanilla-extra-villager / 需求「闲话和名声」 / 场景「传开」
#[test]
fn 传开() {
    let mut t = town(Flat::default(), MORNING);
    t.room(at(0, 0), 4);
    let (knows, hears) = (t.villager(at(-2, 0)), t.villager(at(2, 0)));
    let heard = |t: &Town, id: u32| t.v(id).gossips.value(ME, GossipType::MinorNegative);
    t.edit(knows, |v| v.gossips.add(ME, GossipType::MinorNegative, 25));
    assert_eq!((heard(&t, knows), heard(&t, hears)), (25, 0), "前提：只有一个有闲话");
    t.until(Activity::IDLE, BREED, "传给对方", |t| heard(t, hears) != 0);
    // `GossipType.MINOR_NEGATIVE`：传一次少 20，过一天少 20，不到 2 的不留
    assert_eq!((heard(&t, knows), heard(&t, hears)), (25, 5));

    t.g.lv.time += 24_000;
    t.live_for(Activity::IDLE, 5);
    assert_eq!(heard(&t, knows), 5, "过一天淡一些");
    assert!(t.v(hears).gossips.is_empty(), "少的先没了");
    t.g.lv.time += 24_000;
    t.live_for(Activity::IDLE, 5);
    assert!(t.v(knows).gossips.is_empty() && t.v(hears).gossips.is_empty(), "过够天数都没了");
}

// ---------------- 审查里补的 ----------------

/// 走命令那条路，不许报错。
fn run(t: &mut Town, command: &str) {
    let out = t.g.execute(command, PermissionLevel::Owners, &mut t.w);
    assert!(out.error.is_none(), "前提：{command} 报错：{:?}", out.error);
}

/// 地上放一件东西，马上捡得起来。
fn drop_at(t: &mut Town, p: IVec3, s: Stack) {
    t.g.drops.spawn_item(on(p), DVec3::ZERO, s, 0);
}

fn has(t: &Town, id: u32, name: &str) -> i32 {
    t.v(id).inventory.count(name)
}

/// 能力 vanilla-extra-villager / 需求「找工作」 / 场景「死了」
#[test]
fn 死了() {
    for alone in [false, true] {
        let mut t = town(Flat::default(), MORNING);
        t.room(at(0, 0), 7);
        let (job, bed) = (at(3, 3), at(-4, -3));
        t.set(&[(job, block("composter"))]);
        t.bed(bed);
        let id = t.villager(at(0, 0));
        t.until(Activity::IDLE, FIND, "有工作、有床", |t| t.v(id).profession == FARMER && t.place(id, &mem::HOME) == Some(bed));
        assert_eq!((t.free(job), t.free(bed)), (0, 0), "前提：都占着");
        if alone {
            // 一个玩家都不在，命令从控制台来
            t.g.leave(PLAYER).expect("前提：甲在场");
            t.tick();
        }
        run(&mut t, "kill @e[type=minecraft:villager]");
        t.tick();
        assert_eq!((t.free(job), t.free(bed)), (1, 1), "死了就放开，没人在场：{alone}");
    }
}

/// 能力 vanilla-extra-villager / 需求「找工作」 / 场景「读档以后马上死」
#[test]
fn 读档以后马上死() {
    let mut t = town(Flat::default(), MORNING);
    let job = at(1, 1);
    t.set(&[(job, block("composter"))]);
    let old = t.villager(at(0, 0));
    t.until(Activity::IDLE, FIND, "变成农民", |t| t.v(old).profession == FARMER);
    let saved = t.mob(old).save_ext();
    t.g.mobs.list.clear();
    let id = t.g.mobs.spawn(kind("villager"), on(at(0, 0)), false, false);
    let hooks = t.hooks.clone();
    t.g.mobs.get_mut(id).expect("刚放的").load_ext(&saved, &hooks);
    assert!(t.mob(id).brain().is_none(), "前提：一刻都还没走，Brain 没建");
    assert_eq!(t.free(job), 0, "前提：还占着");
    run(&mut t, "kill @e[type=minecraft:villager]");
    assert_eq!(t.free(job), 1, "照样放开");
}

/// 能力 vanilla-extra-villager / 需求「村民」 / 场景「写坏的存档」
#[test]
fn 写坏的存档() {
    let mut t = town(Flat::default(), MORNING);
    let huge = i64::MAX;
    run(
        &mut t,
        &format!(
            r#"summon minecraft:villager 0.5 64 0.5 {{VillagerData:{{profession:"minecraft:farmer",level:1,type:"minecraft:plains"}},FoodLevel:2147483647,Xp:2147483647,RestocksToday:-2147483648,LastRestock:{huge}L,LastGossipDecay:-{huge}L,Gossips:[{{Target:[I;0,0,0,1],Type:"trading",Value:0}},{{Target:[I;0,0,0,2],Type:"major_negative",Value:2147483647}}]}}"#
        ),
    );
    let [id] = t.villagers()[..] else { panic!("前提：放了一只") };
    assert_eq!(t.v(id).gossips.value(ME, GossipType::Trading), 0, "0 点的闲话不算");
    t.edit(id, |v| assert!(v.should_restock(24_000, 2) || v.restocks_today == 0, "补货的次数不是负的"));
    let other = t.villager(at(2, 0));
    // 打、过天、碰面，都不崩
    t.punch(id);
    t.g.lv.time += 48_000;
    t.live_for(Activity::IDLE, 1500);
    assert!(t.mob(id).alive() && t.mob(other).alive());
    // 名声是负的、倍数大得离谱：取反也不能溢出
    t.edit(id, |v| {
        let mut o = wheat_offer();
        o.price_multiplier = 1e9;
        v.offers = Some(MerchantOffers(vec![o]));
        v.gossips.add(ME, GossipType::MajorNegative, 100);
        v.update_special_prices(ME);
    });
}

/// 能力 vanilla-extra-villager / 需求「找工作」 / 场景「命令换职业」
#[test]
fn 命令换职业() {
    let mut t = town(Flat::default(), WORK_TIME);
    let (barrel, bin) = (at(4, 0), at(-4, 0));
    let id = t.villager(at(0, 0));
    t.set(&[(barrel, block("barrel"))]);
    t.until(Activity::IDLE, FIND, "变成渔夫", |t| t.v(id).profession_name() == "fisherman");
    t.set(&[(barrel, AIR), (bin, block("composter"))]);
    run(&mut t, r#"data merge entity @e[type=minecraft:villager,limit=1] {VillagerData:{profession:"minecraft:farmer",level:1,type:"minecraft:plains"},Xp:5}"#);
    assert_eq!(t.v(id).profession, FARMER, "前提：换了");
    // 有经验的不会变回无业；还照渔夫想事情的话，永远不认堆肥桶
    t.until(Activity::IDLE, FIND, "照新职业找工作方块", |t| t.place(id, &mem::JOB_SITE) == Some(bin));
}

/// 右键点一格床。
fn use_bed(t: &mut Town, head: IVec3) {
    let p = on(head) + DVec3::X * 1.5;
    (t.g.player.pos, t.g.player.old_pos) = (p, p);
    let hit = BlockHit { pos: head, normal: IVec3::Y, point: on(head) + DVec3::Y * 0.5625, inside: false };
    t.g.act(Action::UseItemOn { hit }, &mut t.w);
}

/// 能力 vanilla-extra-villager / 需求「一天怎么过」 / 场景「赶下床」
#[test]
fn 赶下床() {
    let head = at(-4, -3);
    let (mut t, id) = asleep(head);
    let told = |t: &Town| t.g.out.iter().any(|o| matches!(o, Out::Say("block.minecraft.bed.occupied", _)));
    use_bed(&mut t, head);
    t.tick();
    assert!(!t.mob(id).is_sleeping(), "起来了");
    assert!(!t.occupied(head), "床空出来");
    assert!(!told(&t), "没有提示");
    assert!(t.g.sleep.is_none() && t.g.spawn.is_none(), "玩家没有躺下，也没有设重生点");
    // 标着有人、上面没有村民的才提示
    let taken = world::blocks::reg().with_bool(t.at(head), "occupied", true);
    t.set(&[(head, taken)]);
    use_bed(&mut t, head);
    t.tick();
    assert!(told(&t), "床上不是村民的有提示");
}

/// 能力 vanilla-extra-villager / 需求「一天怎么过」 / 场景「赶下床」：赶的那一下还没轮到它，先挨了打，下一次照样睡得着。
#[test]
fn 赶的时候又挨打() {
    let head = at(-4, -3);
    let (mut t, id) = asleep(head);
    // 玩家点床在生物走之前结算：记上了，还没轮到它
    assert!(t.g.mobs.kick_out_of_bed(head), "前提：赶的是它");
    wake(&mut t, id);
    t.until(Activity::REST, FIND, "又睡下", |t| t.mob(id).is_sleeping());
    for n in 0..10 {
        t.live(Activity::REST);
        assert!(t.mob(id).is_sleeping(), "第 {n} 刻：没人赶，一直睡着");
    }
}

/// 打一下，当场就醒。
fn wake(t: &mut Town, id: u32) {
    let i = t.g.mobs.find(id).expect("还在");
    assert!(t.g.mobs.hurt(&game::access::Sight(&t.w), i, 1.0, 0, None, 0.0), "前提：打中了");
    assert!(!t.mob(id).is_sleeping(), "前提：打醒了");
}

/// 能力 vanilla-extra-villager / 需求「一天怎么过」 / 场景「刚躺下就挨打」
#[test]
fn 刚躺下就挨打() {
    let head = at(-4, -3);
    let mut t = town(Flat::default(), MORNING);
    t.room(at(0, 0), 7);
    t.bed(head);
    let id = t.villager(at(4, 4));
    t.until(Activity::IDLE, FIND, "认好床", |t| t.place(id, &mem::HOME) == Some(head));
    t.g.time.set(NIGHT);
    let full = t.mob(id).health;
    let mut n = 0;
    while t.mob(id).health == full {
        assert!(n < FIND, "前提：{FIND} 刻里该躺下");
        // 床面上方一小块带电：站在旁边的碰不到，躺下的那一刻、生物都走完以后电它
        let c = on(head) + DVec3::Y * 0.7;
        t.g.lv.razor_shocks.push(sim::Aabb { min: c - 0.15, max: c + 0.15 });
        t.live(Activity::REST);
        n += 1;
    }
    assert!(t.mob(id).brain().is_some_and(|b| b.has_memory(&mem::LAST_SLEPT)), "前提：是躺下以后挨的");
    assert!(!t.mob(id).is_sleeping(), "起来了");
    for _ in 0..3 {
        assert!(!t.occupied(head), "没有人躺着，床空着");
        t.tick();
    }
}

/// 能力 vanilla-extra-villager / 需求「一天怎么过」 / 场景「有人的床」
#[test]
fn 有人的床() {
    let head = at(-4, -3);
    let mut t = town(Flat::default(), MORNING);
    t.room(at(0, 0), 7);
    t.bed(head);
    let id = t.villager(at(4, 4));
    t.until(Activity::IDLE, FIND, "认好床", |t| t.place(id, &mem::HOME) == Some(head));
    t.g.time.set(13_000.0);
    // 天黑没黑是走一刻时算的
    t.live(Activity::IDLE);
    use_bed(&mut t, head);
    t.tick();
    assert!(t.g.sleep.is_some() && t.occupied(head), "前提：玩家睡在上面");
    for _ in 0..90 {
        t.live(Activity::REST);
        assert!(!t.mob(id).is_sleeping(), "不躺玩家睡着的床");
    }
    assert!(t.g.sleep.is_some(), "前提：玩家一直睡着");
}

/// 能力 vanilla-extra-villager / 需求「一天怎么过」 / 场景「床没了」
#[test]
fn 床没了() {
    let head = at(-4, -3);
    let (mut t, id) = asleep(head);
    // 连脚带头拆掉：起来的时候不能把床头又放回去
    t.set(&[(head, AIR), (head - IVec3::Z, AIR)]);
    t.live_for(Activity::REST, 2);
    assert!(!t.mob(id).is_sleeping(), "起来了");
    assert_eq!((t.at(head), t.at(head - IVec3::Z)), (AIR, AIR), "床没有回来");

    // 起来的时候床还在，把床改成没人之前拆了
    let (mut t, id) = asleep(head);
    wake(&mut t, id);
    t.set(&[(head, AIR), (head - IVec3::Z, AIR)]);
    t.live_for(Activity::REST, 2);
    assert_eq!((t.at(head), t.at(head - IVec3::Z)), (AIR, AIR), "床没有回来");
}

/// 能力 vanilla-extra-villager / 需求「食物和生小孩」 / 场景「捡东西」
#[test]
fn 捡东西() {
    let mut t = town(Flat::default(), MORNING);
    let (id, still) = (t.villager(at(0, 0)), t.villager(at(20, 0)));
    t.g.mobs.get_mut(still).expect("还在").set(flag::NO_AI, true);
    for p in [at(0, 0), at(20, 0)] {
        drop_at(&mut t, p, st("bread", 3));
        drop_at(&mut t, p, st("dirt", 5));
    }
    t.live(Activity::IDLE);
    t.live(Activity::IDLE);
    assert_eq!((has(&t, id, "bread"), has(&t, id, "dirt")), (3, 0), "要面包，不要泥土");
    assert_eq!((has(&t, still, "bread"), has(&t, still, "dirt")), (3, 0), "没有 AI 的照样捡");
    let left: Vec<_> = t.g.drops.list.iter().map(|d| (d.stack.name(), d.stack.count)).collect();
    assert_eq!(left, [("dirt", 5), ("dirt", 5)], "地上只剩泥土");
    let picked = t.heard.iter().filter(|s| *s == "minecraft:entity.item.pickup").count();
    assert_eq!(picked, 2, "各捡一次，各响一声");
}

/// 能力 vanilla-extra-villager / 需求「食物和生小孩」 / 场景「分吃的」
#[test]
fn 分吃的() {
    let mut t = town(Flat::default(), MORNING);
    t.room(at(0, 0), 4);
    let (rich, poor) = (t.villager(at(-2, 0)), t.villager(at(2, 0)));
    t.feed(rich, 60);
    t.until(Activity::IDLE, BREED, "缺的都捡起来", |t| has(t, rich, "bread") + has(t, poor, "bread") == 60 && has(t, poor, "bread") > 30);
    // 多于半叠的扔一半，多于 24 个的扔到剩 24 个（`TradeWithVillager.throwHalfStack`），一刻扔一次
    assert_eq!((has(&t, rich, "bread"), has(&t, poor, "bread")), (24, 36));
}

/// 能力 vanilla-extra-villager / 需求「种地」 / 场景「堆肥和面包」
#[test]
fn 堆肥和面包() {
    let (mut t, _) = farm(None);
    let [id] = t.villagers()[..] else { panic!("前提：一个农民") };
    t.edit(id, |v| {
        assert_eq!(v.inventory.add(st("wheat_seeds", 32)), 32, "前提：装得下");
        assert_eq!(v.inventory.add(st("wheat", 9)), 9, "前提：装得下");
    });
    let level = |t: &Town| world::blocks::reg().get(t.at(at(0, 0)), "level").and_then(|l| l.parse::<i32>().ok()).expect("还是堆肥桶");
    assert_eq!((level(&t), has(&t, id, "bread")), (0, 0), "前提：桶空着、没有面包");
    t.until(Activity::WORK, HARVEST, "堆了肥、做了面包", |t| level(t) > 0 && has(t, id, "bread") >= 3);
    assert!(has(&t, id, "wheat_seeds") >= 10, "种子留着 10 个");
}

/// 能力 vanilla-extra-villager / 需求「种地」 / 场景「催熟」
#[test]
fn 催熟() {
    let (mut t, crop) = farm(None);
    let [id] = t.villagers()[..] else { panic!("前提：一个农民") };
    t.w.cells.insert(crop.to_array(), with(block("wheat"), "age", "0"));
    t.edit(id, |v| assert_eq!(v.inventory.add(st("bone_meal", 5)), 5));
    // 没有随机刻，自己不长
    t.until(Activity::WORK, HARVEST, "小麦长了", |t| t.at(crop) != with(block("wheat"), "age", "0"));
    assert!(has(&t, id, "bone_meal") < 5, "用掉了骨粉");
}
