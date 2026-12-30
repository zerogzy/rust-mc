//! 测试台：装了农夫乐事和玉米乐事的一整局，地面 y < 64 是石头。

use game::access::{EditWorld, edit};
use game::{Action, Game, NoHost, PlayerAct};
use glam::{DVec3, IVec3};
use modapi::{Effect, Slot, Stack};
use modtest::{RulesDir, modjar};
use sim::Blocks;
use sim::collide::BlockHit;
use sim::hooks::Hooks;
use sim::place::Edits;
use sim::player::GameMode;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use world::{AIR, BlockId, STONE, reg};

pub const NS: &str = "corn_delight:";

/// 装上模组的方块、物品和配方，一个进程一次。
pub fn install() -> &'static Arc<Hooks> {
    static HOOKS: OnceLock<Arc<Hooks>> = OnceLock::new();
    HOOKS.get_or_init(|| {
        let mut jars = modjar::Jars::empty();
        jars.add_bundled("farmersdelight", farmersdelight::RESOURCES);
        jars.add_bundled("corn_delight", corn_delight::RESOURCES);
        modjar::install(jars).expect("装得上自带的数据");
        let rules = RulesDir::new();
        let env = sim::hooks::Env { rules_dir: rules.path().to_path_buf() };
        let built = sim::hooks::build_all(&[&farmersdelight::MOD, &corn_delight::MOD], &env).unwrap_or_else(|e| panic!("应通过启动检查：{e}"));
        Arc::new(built.install().expect("一个进程只装这一次"))
    })
}

/// 物品：有这个模组的就是它，没有就是原版的。
pub fn st(name: &str, n: u8) -> Slot {
    install();
    let s = Stack::named(&format!("{NS}{name}"), n).or_else(|| Stack::named(&format!("farmersdelight:{name}"), n)).or_else(|| Stack::named(name, n));
    assert!(s.is_some(), "没有物品 {name}");
    s
}

/// 不带命名空间的名字和个数。
pub fn short(s: &Slot) -> Option<(&'static str, u8)> {
    s.clone().map(|s| (s.name().strip_prefix(NS).unwrap_or(s.name()), s.count))
}

/// 放在干地方的样子。
pub fn block(name: &str) -> BlockId {
    install();
    let id = reg().default_of(&format!("{NS}{name}")).or_else(|| reg().default_of(name)).unwrap_or_else(|| panic!("没有方块 {name}"));
    if reg().get(id, "waterlogged").is_some() { reg().with(id, "waterlogged", "false") } else { id }
}

pub fn effect(name: &str) -> Effect {
    install();
    Effect::parse(&format!("{NS}{name}")).unwrap_or_else(|| panic!("没有效果 {name}"))
}

#[derive(Default)]
pub struct Flat(pub HashMap<[i32; 3], BlockId>);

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
    fn roof(&self, _: i32, _: i32) -> i32 {
        64
    }
}

pub struct Rig {
    pub g: Game,
    pub w: Flat,
}

impl Rig {
    pub fn new() -> Self {
        let hooks = install().clone();
        let mut g = Game::new(DVec3::new(0.5, 64.0, -2.5), GameMode::Survival);
        g.lv.set_hooks(hooks.clone());
        g.mobs.set_hooks(hooks);
        g.player.on_ground = true;
        g.player.flying = false;
        g.spawned = true;
        g.inv = Default::default();
        g.world_spawn = Some(IVec3::new(0, 64, 0));
        g.time.set(6000.0);
        Self { g, w: Flat::default() }
    }

    pub fn edit<T>(&mut self, f: impl FnOnce(&mut Edits) -> T) -> T {
        edit(&mut self.w, &mut self.g.lv, f)
    }

    pub fn put(&mut self, id: BlockId, at: [i32; 3]) -> IVec3 {
        let p = IVec3::from(at);
        self.edit(|e| e.set(p, id));
        p
    }

    pub fn at(&self, p: IVec3) -> BlockId {
        self.w.block(p.x, p.y, p.z)
    }

    pub fn prop(&self, p: IVec3, name: &str) -> Option<&'static str> {
        reg().get(self.at(p), name)
    }

    /// 方块实体第 `i` 格里是什么、几个。
    pub fn slot(&self, p: IVec3, i: usize) -> Option<(&'static str, u8)> {
        self.g.lv.entities.get(&p).and_then(|b| short(&b.items[i]))
    }

    pub fn hold(&mut self, held: Slot, sneak: bool) {
        self.g.inv.items[self.g.inv.selected] = held;
        self.g.player.crouching = sneak;
        self.g.hands_on.shift = sneak;
    }

    pub fn held(&self) -> Slot {
        self.g.inv.items[self.g.inv.selected].clone()
    }

    /// 手里拿着 `held`，右键这一格；返回手里剩的。
    pub fn click(&mut self, p: IVec3, held: Slot, sneak: bool) -> Slot {
        self.g.player.pos = p.as_dvec3() + DVec3::new(0.5, 0.0, -1.5);
        // 站过去，不是一路摔过来的：摔了多高不清掉会越攒越多，落地就摔死了
        (self.g.player.delta, self.g.player.fall_distance) = (DVec3::ZERO, 0.0);
        self.hold(held, sneak);
        let hit = BlockHit { pos: p, normal: IVec3::Y, point: p.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), inside: false };
        self.g.act(Action::UseItemOn { hit }, &mut self.w);
        self.held()
    }

    /// 站在地上点 (x, 63, z) 的顶面，把 `held` 放下去。
    pub fn place(&mut self, held: Slot, at: [i32; 3]) -> IVec3 {
        let p = IVec3::from(at);
        self.g.player.pos = p.as_dvec3() + DVec3::new(0.5, 0.0, -2.5);
        (self.g.player.delta, self.g.player.fall_distance) = (DVec3::ZERO, 0.0);
        self.hold(held, false);
        let hit = BlockHit { pos: p - IVec3::Y, normal: IVec3::Y, point: p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), inside: false };
        self.g.act(Action::UseItemOn { hit }, &mut self.w);
        p
    }

    /// 松开右键。
    pub fn release(&mut self) {
        self.g.act(Action::PlayerAction { action: PlayerAct::ReleaseUseItem, pos: IVec3::ZERO, direction: IVec3::ZERO }, &mut self.w);
    }

    /// 拆这一格，照平常掉东西。
    pub fn smash(&mut self, p: IVec3) {
        self.edit(|e| e.dig_quiet(p, None, false));
        self.run(1);
    }

    /// 对空右键。
    pub fn use_item(&mut self, held: Slot) {
        self.hold(held, false);
        self.g.act(Action::UseItem, &mut self.w);
    }

    pub fn tick(&mut self) {
        self.g.tick(&mut self.w, &mut NoHost::default());
    }

    pub fn run(&mut self, n: usize) {
        for _ in 0..n {
            self.tick();
        }
    }

    pub fn has(&self, name: &str) -> bool {
        self.g.player.vitals.has(effect(name))
    }

    /// 掉在地上和捡到身上的东西，按名字合计。
    pub fn loose(&self) -> HashMap<&'static str, u32> {
        let mut out = HashMap::new();
        for s in self.g.drops.list.iter().map(|d| d.stack.clone()).chain(self.g.inv.items.iter().flatten().cloned()) {
            let (n, k) = short(&Some(s)).expect("是一叠东西");
            *out.entry(n).or_insert(0) += k as u32;
        }
        out
    }

    /// 地上、身上都清掉。
    pub fn sweep(&mut self) {
        self.g.drops.list.clear();
        self.g.inv = Default::default();
    }
}
