//! 场景测试用的一局：平地、装了农夫琐事2 的权威世界，一个玩家站在 (0.5, 64, 0.5)，生存模式。

use farmers_dislikes::animals::{self, Care};
use game::access::EditWorld;
use game::{Action, Game, NoHost, Pointed, Show};
use glam::{DVec3, IVec3};
use modtest::{RulesDir, modjar};
use sim::Blocks;
use sim::collide::BlockHit;
use sim::hooks::Hooks;
use sim::item::{Slot, Stack};
use sim::level::BlockEntity;
use sim::mob::{Kind, Mob};
use sim::player::GameMode;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use world::blocks::reg;
use world::climate::Climate;
use world::{AIR, BlockId, STONE};

/// 装了这个模组的事件总线。一个进程一份：附件的键认的是登记它的那一份。
pub fn hooks() -> Arc<Hooks> {
    static HOOKS: OnceLock<Arc<Hooks>> = OnceLock::new();
    HOOKS
        .get_or_init(|| {
            let mut jars = modjar::Jars::empty();
            jars.add_bundled("farmers_dislikes", farmers_dislikes::RESOURCES);
            modjar::install(jars).expect("装得上自带的数据");
            modtest::install_test_mods_with(&[&farmers_dislikes::MOD]);
            let rules = RulesDir::new();
            let env = sim::hooks::Env { rules_dir: rules.path().to_path_buf() };
            Arc::new(sim::hooks::build(&[&farmers_dislikes::MOD], &env).unwrap_or_else(|e| panic!("应通过启动检查：{e}")))
        })
        .clone()
}

/// 模组自己的东西的完整名字。
pub fn own(name: &str) -> String {
    format!("farmers_dislikes:{name}")
}

pub fn base(name: &str) -> BlockId {
    hooks();
    reg().default_of(name).unwrap_or_else(|| panic!("没有方块 {name}"))
}

/// 方块 `name`，按 `props` 改几个属性。
pub fn state(name: &str, props: &[(&str, &str)]) -> BlockId {
    props.iter().fold(base(name), |id, (k, v)| {
        let new = reg().with(id, k, v);
        assert!(reg().is(new, k, v), "前提：{name} 有属性 {k}={v}");
        new
    })
}

pub fn stack(name: &str, n: u8) -> Slot {
    hooks();
    let s = Stack::named(name, n);
    assert!(s.is_some(), "没有物品 {name}");
    s
}

pub fn kind(name: &str) -> Kind {
    hooks();
    Kind::named(&own(name)).unwrap_or_else(|| panic!("没有 {name}"))
}

/// y < 64 是地（草地：y = 63 是草方块；否则全是石头），改过的格子记在表里。
#[derive(Default)]
pub struct Flat {
    pub over: HashMap<[i32; 3], BlockId>,
    pub grass: bool,
    /// 炎热带：自然生成的名单里没有狼和狐狸。
    pub hot: bool,
}

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.over.get(&[x, y, z]).copied().unwrap_or(match y {
            64.. => AIR,
            63 if self.grass => base("grass_block"),
            _ => STONE,
        })
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.over.extend(list.iter().copied());
        !list.is_empty()
    }
    fn roof(&self, x: i32, z: i32) -> i32 {
        let placed = self.over.iter().filter(|(p, b)| p[0] == x && p[2] == z && **b != AIR).map(|(p, _)| p[1] + 1);
        placed.max().map_or(64, |y| y.max(64))
    }
    fn climate(&self, _: i32, _: i32) -> Climate {
        if self.hot { Climate { temp: 1.0, ..Climate::PLAINS } } else { Climate::PLAINS }
    }
}

pub const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);

pub fn at(x: f64, z: f64) -> DVec3 {
    DVec3::new(x, 64.0, z)
}

pub struct Farm {
    pub g: Game,
    pub w: Flat,
    /// 到现在为止的声音、箱子盖这些。
    pub shows: Vec<Show>,
}

impl Farm {
    /// 白天，石头地，不会自然生成动物。
    pub fn new() -> Self {
        let hooks = hooks();
        let mut g = Game::new(FEET, GameMode::Survival);
        g.lv.set_hooks(hooks.clone());
        g.mobs.set_hooks(hooks);
        g.player.on_ground = true;
        g.spawned = true;
        g.inv = Default::default();
        g.allow_commands = true;
        g.world_spawn = Some(IVec3::new(0, 64, 0));
        g.time.set(6000.0);
        Self { g, w: Flat::default(), shows: Vec::new() }
    }

    pub fn tick(&mut self) {
        // 站着不动的人不会饿死，也不被时间推走
        (self.g.player.vitals.food, self.g.player.vitals.health) = (20, 20.0);
        let t = self.g.tick(&mut self.w, &mut NoHost::default());
        self.shows.extend(t.shows);
    }

    pub fn run(&mut self, n: u32) {
        (0..n).for_each(|_| self.tick());
    }

    pub fn block(&self, p: IVec3) -> BlockId {
        self.w.block(p.x, p.y, p.z)
    }

    pub fn set(&mut self, p: IVec3, id: BlockId) {
        self.w.over.insert(p.to_array(), id);
    }

    pub fn spawn(&mut self, k: Kind, pos: DVec3) -> u32 {
        self.g.mobs.spawn(k, pos, false, false)
    }

    /// 一只养熟了的。
    pub fn kept(&mut self, k: Kind, pos: DVec3) -> u32 {
        let id = self.spawn(k, pos);
        animals::trust(self.mob(id));
        id
    }

    pub fn mob(&mut self, id: u32) -> &mut Mob {
        let i = self.g.mobs.find(id).unwrap_or_else(|| panic!("{id} 号动物应还在"));
        &mut self.g.mobs.list[i]
    }

    pub fn alive(&self, id: u32) -> bool {
        self.g.mobs.get(id).is_some_and(|m| m.alive())
    }

    pub fn care(&mut self, id: u32) -> &mut Care {
        animals::care(self.mob(id))
    }

    /// 某一种的都在哪。
    pub fn all(&self, k: Kind) -> Vec<&Mob> {
        self.g.mobs.list.iter().filter(|m| m.kind == k && m.alive()).collect()
    }

    /// 手里拿着 `held`，右键它；返回手里剩下的。
    pub fn click(&mut self, id: u32, held: Slot, sneak: bool) -> Slot {
        self.hold(held, sneak);
        self.g.act(Action::Interact { entity: Pointed::Mob(id), location: DVec3::ZERO }, &mut self.w);
        self.g.inv.items[self.g.inv.selected].clone()
    }

    pub fn hit(&mut self, id: u32) {
        self.hold(None, false);
        self.g.act(Action::Attack { entity: Pointed::Mob(id) }, &mut self.w);
    }

    /// 手里拿着 `held`，右键这格的顶面；返回手里剩下的。
    pub fn use_on(&mut self, p: IVec3, held: Slot, sneak: bool) -> Slot {
        self.hold(held, sneak);
        let hit = BlockHit { pos: p, normal: IVec3::Y, point: p.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), inside: false };
        self.g.act(Action::UseItemOn { hit }, &mut self.w);
        self.g.inv.items[self.g.inv.selected].clone()
    }

    pub fn hold(&mut self, held: Slot, sneak: bool) {
        let k = self.g.inv.selected;
        self.g.inv.items[k] = held;
        self.g.player.crouching = sneak;
        self.g.hands_on.shift = sneak;
    }

    /// 背包里一共几个 `name`。
    pub fn has(&self, name: &str) -> u32 {
        self.g.inv.items.iter().flatten().filter(|s| s.name() == name).map(|s| s.count as u32).sum()
    }

    /// 地上一共几个 `name`。
    pub fn dropped(&self, name: &str) -> u32 {
        self.g.drops.list.iter().filter(|d| d.stack.name() == name).map(|d| d.stack.count as u32).sum()
    }

    /// 摆一个箱子，里面 `name`。
    pub fn chest(&mut self, p: IVec3, name: &str, n: u8) {
        self.set(p, base("chest"));
        let mut items = vec![None; 27];
        items[0] = stack(name, n);
        self.g.lv.entities.insert(p, BlockEntity { items, ..Default::default() });
    }

    pub fn items(&self, p: IVec3) -> Vec<Slot> {
        self.g.lv.entities.get(&p).map(|b| b.items.clone()).unwrap_or_default()
    }

    pub fn command(&mut self, line: &str) -> Vec<String> {
        self.g.command(line, &mut self.w, &|k: &str, a: &[String]| format!("{k} {}", a.join(" "))).into_iter().map(|l| l.0).collect()
    }
}
