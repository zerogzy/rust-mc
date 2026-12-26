//! 轻松建造走整帧入口的测试。

use crate::camera::Controller;
use crate::effortless::shape::Mode;
use crate::interact::EditWorld;
use crate::options::Act;
use crate::testkit::Flat;
use glam::DVec3;
use sim::item::Stack;
use sim::player::GameMode;
use world::blocks::reg;

/// 点了第一下以后换到不是方块的东西：预览放不出方块，游戏不崩；换回来第二下照样放成。
#[test]
fn 建造到一半换成工具() {
    let mut c = Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    let mut w = Flat::default();
    let mut fx = crate::fx::Fx::new(crate::sound::Sounds::without_device(None));
    c.game.inv.items = [None; 36];
    c.game.inv.items[0] = Stack::named("stone", 10);
    c.game.inv.items[1] = Stack::named("iron_pickaxe", 1);
    c.game.inv.selected = 0;
    let wall = reg().default_of("oak_planks").unwrap();
    for x in -3..=3 {
        w.apply(&[([x, 65, 3], wall)]);
    }
    let blocks = w.0.len();
    c.eff.set_mode(Mode::Line);
    let mut frames = |c: &mut Controller, w: &mut Flat, n: u32| (0..n).for_each(|_| c.frame(0.05, w, &mut fx));
    frames(&mut c, &mut w, 2);
    c.act(Act::Use, true);
    c.act(Act::Use, false);
    frames(&mut c, &mut w, 3);
    assert!(c.eff.building(), "前提：点了第一下，正在建造");

    c.game.inv.selected = 1;
    frames(&mut c, &mut w, 3);
    assert!(!c.eff.preview.done.is_empty(), "前提：换成镐子以后还在算预览");
    assert!(c.eff.preview.done.iter().all(|d| !d.res.ok()), "拿着镐子放不出方块");
    assert_eq!(w.0.len(), blocks);

    c.game.inv.selected = 0;
    frames(&mut c, &mut w, 2);
    c.act(Act::Use, true);
    c.act(Act::Use, false);
    frames(&mut c, &mut w, 3);
    assert!(w.0.len() > blocks, "换回石头，第二下照样放");
}
