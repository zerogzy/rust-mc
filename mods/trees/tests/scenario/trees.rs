//! `trees` 能力的场景测试（openspec 变更 trees-mod，`specs/trees/spec.md`）。

use glam::IVec3;
use modapi::client::foliage::FoliageLook;
use modapi::trees::TreeRules;
use modapi::{BlockId, Env, ModDef, build};
use sim::item::Stack;
use sim::level::{Event, Level, View};
use sim::place::Edits;
use std::sync::RwLock;
use std::collections::HashMap;
use std::sync::Arc;
use world::blocks::reg;
use world::{AIR, STONE};

/// y < 10 是石头。
#[derive(Default)]
struct Map(RwLock<HashMap<IVec3, BlockId>>);

impl View for Map {
    fn block(&self, p: IVec3) -> BlockId {
        self.0.read().unwrap().get(&p).copied().unwrap_or(if p.y < 10 { STONE } else { AIR })
    }
}

struct Sim {
    map: Map,
    lv: Level,
}

impl Sim {
    /// 装了 `trees` 的世界，中间一片草地。
    fn new() -> Self {
        let hooks = build(&[&trees::MOD], &Env::default()).unwrap_or_else(|e| panic!("trees 应通过启动检查：{e}"));
        let mut lv = Level::new(11);
        lv.set_hooks(Arc::new(hooks));
        let mut s = Self { map: Map::default(), lv };
        for x in -14..15 {
            for z in -14..15 {
                s.set([x, 9, z], "grass_block");
            }
        }
        s
    }
    fn edit<R>(&mut self, f: impl FnOnce(&mut Edits) -> R) -> R {
        let mut e = Edits::new(&self.map, &mut self.lv);
        let r = f(&mut e);
        e.flush();
        let l = e.finish();
        self.write(l);
        r
    }
    fn write(&self, l: Vec<([i32; 3], BlockId)>) {
        self.map.0.write().unwrap().extend(l.into_iter().map(|(p, id)| (IVec3::from(p), id)));
    }
    fn set(&mut self, p: [i32; 3], s: &str) {
        let id = reg().parse(s).unwrap_or_else(|| panic!("{s}"));
        self.edit(|e| e.set(IVec3::from(p), id));
    }
    fn tick(&mut self) {
        let l = self.lv.tick(&self.map, IVec3::new(8, 10, 8), 0);
        self.write(l);
    }
    fn count(&self, end: &str) -> usize {
        self.map.0.read().unwrap().iter().filter(|(p, id)| p.y >= 10 && reg().block(**id).name.ends_with(end)).count()
    }
}

/// trees / 树苗分段长成圆枝干的树 / 每种树都能长成、砍断整棵倒
#[test]
fn trees_grow_and_topple() {
    for (sapling, big) in [
        ("oak_sapling", false),
        ("birch_sapling", false),
        ("spruce_sapling", false),
        ("spruce_sapling", true),
        ("jungle_sapling", true),
        ("acacia_sapling", false),
        ("dark_oak_sapling", true),
        ("cherry_sapling", false),
        ("azalea", false),
        ("mangrove_propagule", false),
    ] {
        let mut s = Sim::new();
        let base = if big { vec![(0, 0), (1, 0), (0, 1), (1, 1)] } else { vec![(0, 0)] };
        for &(x, z) in &base {
            s.set([x, 10, z], sapling);
        }
        for _ in 0..120 {
            s.edit(|e| e.bone_meal(IVec3::new(0, 10, 0), 2));
        }
        let (wood, leaves) = (s.count("_branch"), s.count("_leaves"));
        assert!(wood > 8 && leaves > 30, "{sapling}：{wood} {leaves}");
        assert_eq!(s.lv.timber.len(), 0);
        for &(x, z) in &base {
            // 大树用创造模式砍：砍的那几格不掉东西（原版 ServerPlayerGameMode.destroyBlock）
            s.edit(|e| e.dig_quiet(IVec3::new(x, 10, z), None, big));
        }
        let wooden = |s: &Stack| s.name().ends_with("_log") || s.name() == "stick";
        let own = s.lv.events.iter().filter(|e| matches!(e, Event::Pop { stack, .. } if wooden(stack))).count();
        assert!(!big || own == 0, "{sapling}：创造模式砍掉了 {own} 份");
        if sapling != "mangrove_propagule" {
            assert_eq!((s.count("_branch"), s.count("_leaves")), (0, 0), "{sapling}");
            assert_eq!(s.lv.timber.len(), 1);
        }
        s.lv.events.clear();
        let mut ticks = 0;
        while !s.lv.timber.is_empty() {
            s.tick();
            ticks += 1;
            assert!(ticks < 400, "{sapling} 倒不下去");
        }
        let logs = s.lv.events.iter().filter(|e| matches!(e, Event::Pop { stack, .. } if stack.name().ends_with("_log"))).count();
        assert!(logs > 0, "{sapling} 没掉原木");
    }
}

/// 树的规则全游戏只能有一个模组登记（design.md D3）：第二个报错，报错里有两个模组的 id。
#[test]
fn second_tree_rules_is_refused() {
    struct Other;
    impl TreeRules for Other {}
    static OTHER: ModDef = ModDef { id: "rmc_test_trees", deps: &[], init: |r| r.tree_rules(Other) };
    let e = build(&[&trees::MOD, &OTHER], &Env::default()).err().expect("应该启动失败");
    assert!(e.contains(trees::MOD.id) && e.contains(OTHER.id), "{e}");
}

/// trees / 活动画法 / 三种都开
#[test]
fn all_foliage_looks_are_on() {
    let hooks = build(&[&trees::MOD], &Env::default()).unwrap_or_else(|e| panic!("trees 应通过启动检查：{e}"));
    assert_eq!(FoliageLook::of(&hooks), FoliageLook { shell: true, sway: true, litter: true });
    let none = build(&[], &Env::default()).unwrap_or_else(|e| panic!("不装模组应能启动：{e}"));
    assert_eq!(FoliageLook::of(&none), FoliageLook::default(), "没装时照原版");
}
