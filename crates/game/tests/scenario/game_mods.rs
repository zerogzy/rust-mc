//! 场景测试：还写在引擎里的模组界面，开关由权威一侧改（openspec 变更 game-mods，`specs/game-authority/spec.md`）。

use game::access::EditWorld;
use game::menu::UiAct;
use game::{Action, Game};
use glam::DVec3;
use sim::Blocks;
use sim::hooks::{ModDef, SlotTable, SlotType};
use sim::item::Stack;
use sim::player::GameMode;
use std::collections::HashMap;
use world::{AIR, BlockId, STONE};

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

fn item(name: &str, n: u8) -> Stack {
    Stack::named(name, n).unwrap_or_else(|| panic!("应有物品 {name}"))
}

fn ui(g: &mut Game, w: &mut Flat, a: UiAct) {
    g.act(Action::Ui(a), w);
}

// 投影仪、夜视仪、电子战背包：手里、头上、背上真是那件东西才改
#[test]
fn 开关只改对的东西() {
    use sim::tech::projector::Settings;
    // 只有背饰格的饰品栏
    static CURIOS: ModDef = ModDef { id: "curios", deps: &[], init: |r| r.player_slots(SlotType::new("back")) };
    let (mut g, mut w) = (Game::new(FEET, GameMode::Survival), Flat::default());
    g.player.flying = false;
    g.inv.items[0] = Some(item("stone", 1));
    g.inv.extra.install(&SlotTable::of(&sim::hooks::build(&[&CURIOS], &Default::default()).unwrap()));
    let wearing = |g: &Game| (g.inv.items.clone(), g.inv.armor.clone(), g.inv.extra.slots.clone());
    g.inv.armor[3] = Some(item("stone", 1));
    *g.inv.extra.slot_mut(game::extra::BACK).expect("应有背饰格") = Some(item("stone", 1));
    let was = wearing(&g);
    let set = Settings { rot: 6, mode: 9, pos: Some([1, 2, 3]), ..Default::default() };
    ui(&mut g, &mut w, UiAct::Projector { off: false, settings: set.clone() });
    assert_eq!(wearing(&g), was);
    g.inv.items[0] = Some(item("projector", 1));
    ui(&mut g, &mut w, UiAct::Projector { off: false, settings: Settings { mb: Some("没有这种".into()), ..set.clone() } });
    assert_eq!(g.inv.items[0], Some(item("projector", 1)));
    ui(&mut g, &mut w, UiAct::Projector { off: false, settings: set });
    assert_eq!(Settings::of(&g.inv.items[0].clone().unwrap()), Settings { rot: 2, mode: 1, ..Default::default() });
}
