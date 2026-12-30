//! 截图检查：农夫琐事2 的方块、动物各摆一份（`--mods farmers_dislikes --ui-test farm`），
//! `farm:cage` 走到装着鸡的鸡笼前面右键打开它。养熟、放桶、装鸡的笼子都走右键那条路。

use crate::WorldEdit;
use crate::inventory::Stack;
use crate::options::Act;
use ::game::{Action, Pointed};
use glam::{DVec3, IVec3};
use sim::collide::BlockHit;
use sim::mob::{Kind, flag};

/// `--ui-test` 写的是不是这里的视图：`farm` 是空串，`farm:<什么>` 是冒号后面的。
pub(crate) fn view(mode: &str) -> Option<&str> {
    match mode.strip_prefix("farm")? {
        "" => Some(""),
        rest => rest.strip_prefix(':'),
    }
}

#[test]
fn only_its_own_views() {
    assert_eq!((view("farm"), view("farm:cage")), (Some(""), Some("cage")));
    // 别的模组的视图要落到「交给那个模组自己摆」那一支
    for other in ["farmersdelight:scene", "farmersdelight:pot", "farmers_dislikes:x", "curio"] {
        assert_eq!(view(other), None, "{other}");
    }
}

impl crate::App {
    pub(crate) fn farm_scene(&mut self, what: &str) {
        let r = world::blocks::reg();
        let own = |n: &str| format!("farmers_dislikes:{n}");
        if r.default_of(&own("trough")).is_none() {
            return eprintln!("farm 视图要带 --mods farmers_dislikes");
        }
        let mut list = Vec::new();
        let mut put = |x: i32, y: i32, z: i32, n: &str, props: &[(&str, &str)]| {
            let base = r.default_of(n).unwrap_or(world::STONE);
            list.push(([x, y, z], props.iter().fold(base, |id, (k, v)| r.with(id, k, v))));
        };
        for (k, feed) in ["hay", "pig", "chicken"].into_iter().enumerate() {
            let (x, n) = (-8 + k as i32 * 3, (k + 2).to_string());
            put(x, 64, 5, &own("trough"), &[("facing", "north"), ("feed_type", feed), ("level", &n), ("connection", "left")]);
            put(x + 1, 64, 5, &own("trough"), &[("facing", "north"), ("feed_type", feed), ("level", "1"), ("connection", "right")]);
        }
        for (k, c) in ["empty", "milk", "water", "lava", "powder_snow"].into_iter().enumerate() {
            put(2 + k as i32, 64, 5, &own("placed_bucket"), &[("content", c), ("level", if k == 0 { "0" } else { "3" })]);
        }
        for k in 0..4 {
            put(-8 + k * 2, 64, 3, "hay_block", &[]);
            put(-8 + k * 2, 65, 3, &own("laid_chicken_egg"), &[("eggs", &(k + 1).to_string()), ("hatch", &(k % 3).to_string())]);
            put(1 + k, 64, 3, &own("bee_feeder"), &[("fill", &k.to_string())]);
        }
        put(6, 64, 3, &own("dung_block"), &[]);
        put(7, 64, 3, "air", &[]);
        put(8, 64, 3, &own("chicken_cage"), &[("facing", "north")]);
        for x in 0..8 {
            put(x, 63, 8, "farmland", &[]);
            put(x, 64, 8, &["wheat".to_string(), own("short_weeds"), own("fern_weeds")][x as usize % 3], &[]);
        }
        self.streamer.set_blocks(&list);

        let w = &mut WorldEdit(&mut self.streamer, &self.lod);
        let g = &mut self.camera.game;
        g.mobs = sim::mob::Mobs::new(5);
        g.mobs.set_hooks(crate::hooks::shared());
        g.mobs.freeze = true;
        let (home, k) = (g.player.pos, g.inv.selected);
        let named = |n: &str| Kind::named(&own(n)).expect("模组登记过");
        let (rat, sparrow) = (named("rat"), named("sparrow"));
        let kinds = [Kind::Cow, Kind::Pig, Kind::Sheep, Kind::Chicken, rat, rat, sparrow, sparrow, sparrow, sparrow, named("scarecrow")];
        for (i, kind) in kinds.into_iter().enumerate() {
            let pos = DVec3::new(-9.0 + i as f64 * 1.8, 64.0, 11.0);
            let id = g.mobs.spawn(kind, pos, false, false);
            let m = g.mobs.get_mut(id).expect("刚放的");
            (m.yaw, m.yaw_o, m.head, m.head_o, m.on_ground) = (160.0, 160.0, 160.0, 160.0, true);
            match i {
                5 | 7 => (m.stride, m.stride_o, m.walk) = (0.8, 0.8, 3.0),
                8 => m.set(flag::FLY, true),
                9 => m.peck = 55,
                _ => m.peck = if i == 3 { 200 } else { 0 },
            }
            // 喂一口养熟；牛肚子下面放一桶两份的奶
            let mut give = |held: &str, sneak: bool| {
                (g.player.pos, g.player.crouching) = (pos - DVec3::Z * 2.0, sneak);
                g.inv.items[k] = Stack::named(held, 1);
                g.act(Action::Interact { entity: Pointed::Mob(id), location: DVec3::ZERO }, w);
            };
            match kind {
                Kind::Cow => {
                    give("wheat", false);
                    give(&own("partial_milk_bucket_2"), true);
                }
                Kind::Pig => give("carrot", false),
                Kind::Sheep => give("wheat", false),
                Kind::Chicken => give("wheat_seeds", false),
                _ => {}
            }
        }
        // 装着鸡的笼子：饱 3 分、4 点血（物品上的记法见模组的 `cage::tag`）
        let floor = IVec3::new(7, 63, 3);
        (g.player.pos, g.player.crouching) = (floor.as_dvec3() + DVec3::new(0.5, 1.0, -1.5), false);
        g.inv.items[k] = Stack::named(&own("chicken_cage"), 1).map(|s| Stack { tag: 1 << 31 | 3 << 8 | 8, ..s });
        g.act(Action::UseItemOn { hit: BlockHit { pos: floor, normal: IVec3::Y, point: floor.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), inside: false } }, w);
        if let Some(b) = g.lv.entities.get_mut(&(floor + IVec3::Y)) {
            (b.items[0], b.items[1], b.items[2]) = (Stack::named("wheat_seeds", 12), Stack::named("egg", 3), Stack::named(&own("dung_block"), 5));
        }

        g.player.pos = home;
        let st = |n: &str| Stack::named(&own(n), 1);
        g.inv.items[..9].clone_from_slice(&[Stack::named("wheat", 1), st("iron_sickle"), st("shepherd_staff"), st("scarecrow"), st("partial_milk_bucket_2"), st("milk_bottle"), st("bee_feeder"), st("trough"), st("chicken_cage")]);
        let rest = ["mature_compost", "truffle", "fried_egg", "sugar_syrup", "dung_block", "rat_spawn_egg", "sparrow_spawn_egg", "wooden_sickle", "stone_sickle", "copper_sickle", "golden_sickle", "diamond_sickle", "partial_water_bucket_1", "water_bottle"];
        for (i, n) in rest.into_iter().enumerate() {
            g.inv.items[9 + i] = st(n);
        }
        (g.inv.selected, g.inv.offhand) = (0, Stack::named("carrot", 1));
        if what == "cage" {
            let p = &mut g.player;
            p.pos = DVec3::new(7.5, 64.0, 1.0);
            (p.old_pos, p.y_rot, p.x_rot) = (p.pos, 0.0, 28.0);
            self.camera.act(Act::Use, true);
            self.camera.act(Act::Use, false);
        }
    }
}
