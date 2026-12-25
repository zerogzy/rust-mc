//! 放置 / 破坏方块的规则在 `game::interact`；这里是 client 用的名字和走真实按键的测试。

pub use ::game::access::{EditWorld, Sight, edit, fluid_at};
pub use ::game::body::Seat;
pub use ::game::interact::*;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::{Inventory, Stack};
    use crate::testkit::{Flat, nobody};
    use glam::{DVec3, IVec3};
    use sim::Blocks;
    use sim::haul::Load;
    use sim::level::{Kind, Level};
    use sim::player::{GameMode, Player};
    use world::AIR;
    use world::blocks::reg;

    #[test]
    fn carry_on() {
        let r = reg();
        let mut w = Flat::default();
        let mut inv = Inventory::default();
        let mut p = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        (p.y_rot, p.x_rot, p.on_ground) = (0.0, 48.0, true);
        let mut it = Interact::default();
        let mut lv = Level::new(1);
        // 模组列表里有 carryon 才能搬（mod-client-render D7）
        let carryon = modlist::ALL.iter().copied().filter(|m| m.id == "carryon").collect::<Vec<_>>();
        lv.set_hooks(std::sync::Arc::new(sim::hooks::build(&carryon, &sim::hooks::Env::default()).expect("Carry On 应通过启动检查")));
        let mut mobs = sim::mob::Mobs::new(1);
        let mut click = |it: &mut Interact, p: &mut Player, inv: &mut Inventory, w: &mut Flat, lv: &mut Level, shift: bool| {
            it.press_use();
            it.tick(p, shift, inv, w, lv, &mut nobody(&mut mobs));
            it.ready_use();
        };
        let chest = r.default_of("chest").unwrap();
        w.apply(&[([0, 64, 1], chest)]);
        let full = sim::level::BlockEntity { items: vec![Stack::named("stone", 64); 27], ..Default::default() };
        lv.restore(IVec3::new(0, 64, 1), Kind::Chest, full);
        // 没潜行：打开箱子，不抱
        click(&mut it, &mut p, &mut inv, &mut w, &mut lv, false);
        assert!(inv.carry.is_none());
        it.events.clear();
        click(&mut it, &mut p, &mut inv, &mut w, &mut lv, true);
        assert!(matches!(inv.carry.as_deref(), Some(Load::Block { id, inside: Some(_), .. }) if *id == chest));
        assert!(w.block(0, 64, 1) == AIR && !lv.entities.contains_key(&IVec3::new(0, 64, 1)));
        assert!(lv.events.iter().all(|e| !matches!(e, sim::level::Event::Pop { .. })));
        assert!((inv.carry.as_ref().unwrap().burden() - 0.55).abs() < 1e-5);
        // 抱着时选中格不进东西
        inv.items[0] = None;
        assert_ne!(inv.free_slot(), Some(0));
        // 对着地面放下：东西都还在
        p.x_rot = 60.0;
        click(&mut it, &mut p, &mut inv, &mut w, &mut lv, false);
        assert!(inv.carry.is_none());
        assert_eq!(r.block(w.block(0, 64, 1)).name, "chest");
        assert_eq!(lv.entities[&IVec3::new(0, 64, 1)].items.iter().flatten().count(), 27);
        // 石头抱不动
        p.x_rot = 48.0;
        w.apply(&[([0, 64, 1], world::STONE)]);
        click(&mut it, &mut p, &mut inv, &mut w, &mut lv, true);
        assert!(inv.carry.is_none());
    }

    #[test]
    fn right_click_flow() {
        let r = reg();
        let mut w = Flat::default();
        let mut inv = Inventory::default();
        let mut p = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        (p.y_rot, p.x_rot, p.on_ground) = (0.0, 40.0, true); // 看向 +Z 的地面
        let mut it = Interact::default();
        let mut lv = Level::new(1);
        let click = |it: &mut Interact, p: &mut Player, inv: &mut Inventory, w: &mut Flat, lv: &mut Level| {
            it.press_use();
            it.tick(p, false, inv, w, lv, &mut nobody(&mut sim::mob::Mobs::new(1)));
            std::mem::take(&mut it.events)
        };
        inv.items[0] = Some(Stack::new(r.default_of("oak_door").unwrap(), 2));
        assert!(click(&mut it, &mut p, &mut inv, &mut w, &mut lv).iter().any(|e| matches!(e, Event::Placed { .. })));
        let door = *w.0.keys().min_by_key(|k| k[1]).unwrap();
        let [x, y, z] = door;
        assert_eq!((y, w.0.len(), inv.items[0].unwrap().count), (64, 2, 1));
        assert!(r.is(w.block(x, y + 1, z), "half", "upper"));
        // 手里拿着门点门：开门，不放
        lv.events.clear();
        click(&mut it, &mut p, &mut inv, &mut w, &mut lv);
        assert!(lv.events.iter().any(|e| matches!(e, sim::level::Event::Sound { name, .. } if name == "block.wooden_door.open")));
        assert!(r.is(w.block(x, y, z), "open", "true") && r.is(w.block(x, y + 1, z), "open", "true"));
        // 先关上（开着时准星会穿过去打到地板）
        w.apply(&[([x, y, z], r.with(w.block(x, y, z), "open", "false")), ([x, y + 1, z], r.with(w.block(x, y + 1, z), "open", "false"))]);
        // 创造模式拆掉：两半都没了，不掉东西
        p.set_mode(GameMode::Creative);
        it.press_attack();
        lv.events.clear();
        it.tick(&mut p, false, &mut inv, &mut w, &mut lv, &mut nobody(&mut sim::mob::Mobs::new(1)));
        assert_eq!((w.block(x, y, z), w.block(x, y + 1, z)), (AIR, AIR));
        assert!(lv.events.iter().all(|e| !matches!(e, sim::level::Event::Pop { .. })));
        // 按钮：放在地上、按下、20 刻后弹回来
        it.attack_down = false;
        inv.items[0] = Some(Stack::new(r.default_of("stone_button").unwrap(), 1));
        click(&mut it, &mut p, &mut inv, &mut w, &mut lv);
        let b = *w.0.iter().find(|(_, id)| r.block(**id).name == "stone_button").unwrap().0;
        p.x_rot = {
            let d = DVec3::new(b[0] as f64 + 0.5, 64.06, b[2] as f64 + 0.5) - DVec3::new(0.5, 64.0 + p.eye_height_target() as f64, 0.5);
            (-d.y).atan2(d.with_y(0.0).length()).to_degrees() as f32
        };
        click(&mut it, &mut p, &mut inv, &mut w, &mut lv);
        let on = |w: &Flat| r.is(w.block(b[0], b[1], b[2]), "powered", "true");
        assert!(on(&w));
        for k in 1..=20 {
            assert!(on(&w), "第 {k} 刻就弹了");
            let l = {
                let v = Sight(&w);
                lv.tick(&v, IVec3::new(0, 64, 0), 1)
            };
            w.apply(&l);
        }
        assert!(!on(&w));
        // 镐子挖石头：比手快，掉圆石，掉耐久
        (p.x_rot, p.y_rot) = (90.0, 0.0);
        p.set_mode(GameMode::Survival);
        inv.items[0] = Stack::named("iron_pickaxe", 1);
        inv.items[1] = None;
        lv.events.clear();
        it.press_attack();
        it.attack_down = true;
        // 上次在创造模式挖过，要先等 5 刻；铁镐挖石头 8 刻（徒手 150 刻）
        let mut n = 0;
        while w.block(0, 63, 0) != AIR && n < 100 {
            it.tick(&mut p, false, &mut inv, &mut w, &mut lv, &mut nobody(&mut sim::mob::Mobs::new(1)));
            n += 1;
        }
        assert!((8..=14).contains(&n), "挖了 {n} 刻");
        it.attack_down = false;
        assert_eq!(w.block(0, 63, 0), AIR);
        assert!(lv.events.iter().any(|e| matches!(e, sim::level::Event::Pop { stack, .. } if stack.name() == "cobblestone")));
        assert_eq!(inv.items[0].unwrap().damage, 1);
        // 水桶倒进坑里，空桶舀回来
        inv.items[0] = Stack::named("water_bucket", 1);
        click(&mut it, &mut p, &mut inv, &mut w, &mut lv);
        assert_eq!(inv.items[0].unwrap().name(), "bucket");
        assert!(sim::fluid::fluid_of(w.block(0, 63, 0)).is_some_and(|f| f.source));
        click(&mut it, &mut p, &mut inv, &mut w, &mut lv);
        assert_eq!((inv.items[0].unwrap().name(), w.block(0, 63, 0)), ("water_bucket", AIR));
        // 吃：不饿吃不下；饿了按住 32 刻吃掉一个，手松开就停；汤喝完留下碗
        w.apply(&[([0, 63, 0], world::STONE)]);
        p.x_rot = -90.0;
        inv.items[0] = Stack::named("bread", 3);
        it.use_down = true;
        it.tick(&mut p, false, &mut inv, &mut w, &mut lv, &mut nobody(&mut sim::mob::Mobs::new(1)));
        assert!(it.eating.is_none());
        p.vitals.food = 10;
        for _ in 0..10 {
            it.tick(&mut p, false, &mut inv, &mut w, &mut lv, &mut nobody(&mut sim::mob::Mobs::new(1)));
        }
        assert!(p.vitals.using);
        it.use_down = false;
        it.tick(&mut p, false, &mut inv, &mut w, &mut lv, &mut nobody(&mut sim::mob::Mobs::new(1)));
        assert_eq!((p.vitals.using, p.vitals.food, inv.items[0].unwrap().count), (false, 10, 3));
        it.use_down = true;
        for _ in 0..40 {
            it.tick(&mut p, false, &mut inv, &mut w, &mut lv, &mut nobody(&mut sim::mob::Mobs::new(1)));
            if p.vitals.food == 15 {
                it.use_down = false;
            }
        }
        assert_eq!((p.vitals.food, inv.items[0].unwrap().count), (15, 2));
        inv.items[0] = Stack::named("mushroom_stew", 1);
        it.use_down = true;
        for _ in 0..40 {
            it.tick(&mut p, false, &mut inv, &mut w, &mut lv, &mut nobody(&mut sim::mob::Mobs::new(1)));
        }
        assert_eq!((p.vitals.food, inv.items[0].unwrap().name()), (20, "bowl"));
    }
}
