//! 场景测试用的一局：平地、装了饰品栏和 WarBorn 的权威世界，一个玩家站在 (0.5, 64, 0.5)，生存模式。

use game::access::EditWorld;
use game::{Game, NoHost, Show};
use glam::DVec3;
use modtest::RulesDir;
use sim::Blocks;
use sim::hooks::{Hooks, SlotTable};
use sim::item::{Slot, Stack};
use sim::player::GameMode;
use std::collections::HashMap;
use std::sync::{Arc, Once};
use world::{AIR, BlockId, STONE};

/// 装了模组的事件总线。按键、消息队列在里面，每个测试各要一份。
pub fn hooks() -> Arc<Hooks> {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let mut jars = modjar::Jars::empty();
        jars.add_bundled("curios", curios::RESOURCES);
        jars.add_bundled("warbornrenewed", warbornrenewed::RESOURCES);
        modjar::install(jars).expect("装得上自带的数据");
        modtest::install_test_mods_with(&[&curios::MOD, &warbornrenewed::MOD]);
    });
    let rules = RulesDir::new();
    let env = sim::hooks::Env { rules_dir: rules.path().to_path_buf() };
    Arc::new(sim::hooks::build(&[&curios::MOD, &warbornrenewed::MOD], &env).unwrap_or_else(|e| panic!("应通过启动检查：{e}")))
}

/// 模组自己的物品一件。
pub fn own(name: &str) -> Slot {
    let s = Stack::named(&format!("warbornrenewed:{name}"), 1);
    assert!(s.is_some(), "没有物品 {name}");
    s
}

/// 夜视仪放下、电子战背包开着的。
pub fn on(s: Slot) -> Slot {
    s.map(|s| Stack { tag: s.tag | 1, ..s })
}

/// y < 64 是石头。
#[derive(Default)]
pub struct Flat(HashMap<[i32; 3], BlockId>);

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

pub struct Stage {
    pub g: Game,
    pub w: Flat,
    pub hooks: Arc<Hooks>,
    /// 到现在为止的声音这些。
    pub shows: Vec<Show>,
}

impl Stage {
    pub fn new() -> Self {
        let hooks = hooks();
        let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        g.lv.set_hooks(hooks.clone());
        g.mobs.set_hooks(hooks.clone());
        g.player.on_ground = true;
        g.player.flying = false;
        g.spawned = true;
        g.inv = Default::default();
        g.inv.extra.install(&SlotTable::of(&hooks));
        g.time.set(6000.0);
        Self { g, w: Flat::default(), hooks, shows: Vec::new() }
    }

    pub fn run(&mut self, n: u32) {
        for _ in 0..n {
            let t = self.g.tick(&mut self.w, &mut NoHost::default());
            self.shows.extend(t.shows);
        }
    }

    /// 听见的本模组的声音，去掉命名空间，取走。
    pub fn heard(&mut self) -> Vec<String> {
        let name = |s: Show| match s {
            Show::Sound { sound, .. } => sound.strip_prefix("warbornrenewed:").map(str::to_owned),
            _ => None,
        };
        std::mem::take(&mut self.shows).into_iter().filter_map(name).collect()
    }
}
