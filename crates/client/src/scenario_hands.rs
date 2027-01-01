//! 主手选左手、副手拿着的东西怎么画、怎么让别人看到（设置页的 `mainHand`，原版 `FirstPersonHandsAndItems`、`ItemInHandLayer`、
//! `HumanoidModel`、`Avatar.DATA_PLAYER_MAIN_HAND`）。
//!
//! 画的测试用石头那个假的方块模型（`install_item_visuals`），一件 36 个顶点，主手的在前、副手的在后。

use crate::blockitem::Verts;
use crate::camera::Controller;
use crate::curio::Gear;
use crate::hand::Hands;
use crate::modworld::ModRender;
use crate::options::{MainHand, Options};
use crate::player_model::{Arms, Show, build, pose};
use crate::scenario_player_sync::Stage;
use crate::testkit::{in_child, install_item_visuals};
use game::interact::Event;
use glam::{DVec3, Mat4, Vec3};
use sim::item::Stack;
use sim::player::{GameMode, Player};

const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);
const LIGHT: [f32; 2] = [1.0, 0.0];
/// 一件石头几个顶点。
const ITEM: usize = 36;

fn stone() -> Option<Stack> {
    Some(Stack::named("stone", 1).expect("物品表里应有石头"))
}

fn player(left_handed: bool) -> Player {
    let mut p = Player::new(FEET, GameMode::Survival);
    p.left_handed = left_handed;
    p
}

/// 两只手拿着这些，已经拿稳了。
fn holding(p: &Player, main: Option<Stack>, off: Option<Stack>) -> Hands {
    let mut h = Hands::default();
    for _ in 0..20 {
        h.tick(p, 0, main.clone());
        h.tick_off(off.clone());
    }
    h
}

fn first(h: &Hands, p: &Player) -> Vec<Vec3> {
    let mut v = Verts::default();
    h.build(&mut v, p, 1.0, Mat4::IDENTITY, LIGHT, None, &ModRender::none());
    v.solid.iter().map(|v| v.pos.into()).collect()
}

fn center(v: &[Vec3]) -> Vec3 {
    v.iter().sum::<Vec3>() / v.len() as f32
}

/// 主手、副手那件各在哪。
#[track_caller]
fn both(v: &[Vec3]) -> [Vec3; 2] {
    assert_eq!(v.len(), 2 * ITEM, "两只手各一件");
    [center(&v[..ITEM]), center(&v[ITEM..])]
}

#[test]
fn first_person_draws_the_offhand_on_the_other_side() {
    in_child(concat!(module_path!(), "::first_person_draws_the_offhand_on_the_other_side"), || {
        install_item_visuals();
        for left in [false, true] {
            let p = player(left);
            let [main, off] = both(&first(&holding(&p, stone(), stone()), &p));
            let side = if left { -1.0 } else { 1.0 };
            assert!(main.x * side > 0.3 && off.x * side < -0.3, "左撇子 {left}：主手 {main}，副手 {off}");
            assert!((main * Vec3::new(-1.0, 1.0, 1.0)).distance(off) < 1e-3, "两边对称：{main} {off}");
            // 副手空着不画手臂；主手空着照样画副手那件
            assert_eq!(first(&holding(&p, stone(), None), &p).len(), ITEM);
            assert!(first(&holding(&p, None, stone()), &p).len() > ITEM, "手臂和副手那件");
        }
    });
}

#[test]
fn first_person_arm_is_mirrored_for_left_handers() {
    let [right, left] = [false, true].map(|l| {
        let p = player(l);
        center(&first(&holding(&p, None, None), &p))
    });
    assert!(right.x > 0.0, "前提：右手在右边：{right}");
    assert!((right * Vec3::new(-1.0, 1.0, 1.0)).distance(left) < 1e-3, "{right} {left}");
}

#[test]
fn each_hand_moves_on_its_own() {
    in_child(concat!(module_path!(), "::each_hand_moves_on_its_own"), || {
        install_item_visuals();
        let p = player(false);
        let rest = both(&first(&holding(&p, stone(), stone()), &p));
        // 只有 `off` 那只手动了
        let only = |h: &Hands, off: bool, what: &str| {
            let now = both(&first(h, &p));
            assert!(now[off as usize].distance(rest[off as usize]) > 0.05, "{what}：那只手要动");
            assert!(now[!off as usize].distance(rest[!off as usize]) < 1e-5, "{what}：另一只手不动");
        };
        for off in [false, true] {
            let mut h = holding(&p, stone(), stone());
            if off { h.swing.start_off() } else { h.swing.start() }
            for _ in 0..3 {
                h.swing.tick();
            }
            only(&h, off, "挥手");
            let mut h = holding(&p, stone(), stone());
            h.item_used(off);
            only(&h, off, "用了一个");
            let mut h = holding(&p, stone(), stone());
            h.eating = Some((off, 10, 32));
            only(&h, off, "吃东西");
        }
        // 举着望远镜看，两只手都不画
        let mut h = holding(&p, stone(), stone());
        h.scoping = true;
        assert!(first(&h, &p).is_empty());
    });
}

/// 拿稳了 `was` 以后换成 `now`（在快捷栏第 `slot` 格，原来在第 0 格），一刻以后主手多高、三刻里最低多高。
fn dip(was: Stack, slot: usize, now: Stack) -> [f32; 2] {
    let p = player(false);
    let mut h = holding(&p, Some(was), None);
    assert_eq!(h.height, 1.0, "前提：拿稳了");
    let each = [0; 3].map(|_| {
        h.tick(&p, slot, Some(now.clone()));
        h.height
    });
    [each[0], each.into_iter().fold(1.0, f32::min)]
}

/// `FirstPersonHandsAndItems.shouldInstantlyReplaceVisibleItem`：同一种东西，内容或个数不一样也要落手；只差耐久、自己用掉几个不落。
#[test]
fn same_item_with_other_contents_dips() {
    let pick = Stack::named("iron_pickaxe", 1).expect("有铁镐");
    let named = Stack { title: sim::item::Name::new("老伙计"), ..pick.clone() };
    for slot in [0, 1] {
        assert!(dip(pick.clone(), slot, named.clone())[0] < 0.7, "第 {slot} 格：起了名的");
        assert_eq!(dip(pick.clone(), slot, Stack { damage: 7, ..pick.clone() }), [1.0; 2], "第 {slot} 格：只差耐久");
        assert_eq!(dip(pick.clone(), slot, pick.clone()), [1.0; 2], "第 {slot} 格：一样的");
    }
    let some = |n| Stack::named("stone", n).expect("有石头");
    assert_eq!(dip(some(9), 0, some(8)), [1.0; 2], "用掉一个");
    assert!(dip(some(9), 0, some(10))[0] < 0.7, "捡到一个");
    // 换了格的，下一刻也还算换
    assert!(dip(some(9), 1, some(8))[1] < 0.3, "换到只有 8 个的那格");
}

/// 副手一样；没有换格这回事。
#[test]
fn offhand_dips_for_other_contents_too() {
    in_child(concat!(module_path!(), "::offhand_dips_for_other_contents_too"), || {
        install_item_visuals();
        let p = player(false);
        let rest = both(&first(&holding(&p, stone(), stone()), &p))[1];
        let after = |now: Stack| {
            let mut h = holding(&p, stone(), stone());
            h.tick_off(Some(now));
            both(&first(&h, &p))[1].distance(rest)
        };
        let s = stone().unwrap();
        assert!(after(Stack { title: sim::item::Name::new("老伙计"), ..s.clone() }) > 0.05);
        assert!(after(s) < 1e-5);
    });
}

/// 背包（`BackpackItem.shouldCauseReequipAnimation`）：内容变了不落手，换格的那一刻落，下一刻直接换上。
#[test]
fn backpack_only_dips_when_the_slot_changes() {
    crate::testkit::with_mods(concat!(module_path!(), "::backpack_only_dips_when_the_slot_changes"), &[&sophisticatedbackpacks::MOD], || {
        let a = Stack::named("sophisticatedbackpacks:backpack", 1).expect("有背包");
        let b = Stack { tag: a.tag + 1, ..a.clone() };
        assert_eq!(dip(a.clone(), 0, b.clone()), [1.0; 2], "同一格里内容变了");
        let [first, low] = dip(a.clone(), 1, b);
        assert!(first < 0.7, "换了格：{first}");
        assert_eq!(low, first, "只落一刻");
        // 两个一模一样的也落
        assert_eq!(dip(a.clone(), 1, a), [first; 2]);
    });
}

/// 转、翻投影仪是改手上那一件（`ProjectorItem` 的 `settings.applyTo`），不落手；换到另一格的另一件要落。
#[test]
fn turning_the_projector_does_not_dip() {
    let a = Stack::named("projector", 1).expect("有投影仪");
    let b = Stack { tag: a.tag + 1, ..a.clone() };
    assert_eq!(dip(a.clone(), 0, b.clone()), [1.0; 2]);
    assert!(dip(a, 1, b)[0] < 0.7);
}

/// 换成另一张地图：手落到底以前画的还是原来那张。
#[test]
fn old_map_stays_until_the_hand_is_down() {
    let p = player(false);
    let map = |tag| Stack { tag, ..Stack::named("filled_map", 1).expect("有地图") };
    let mut h = holding(&p, Some(map(1)), Some(map(1)));
    let seen = [0; 3].map(|_| {
        h.tick(&p, 0, Some(map(2)));
        h.tick_off(Some(map(2)));
        [false, true].map(|off| h.drawn(off).map(|s| s.tag))
    });
    assert_eq!(seen, [[Some(1); 2], [Some(1); 2], [Some(2); 2]]);
}

#[test]
fn third_person_draws_both_hands() {
    in_child(concat!(module_path!(), "::third_person_draws_both_hands"), || {
        install_item_visuals();
        for left in [false, true] {
            let p = player(left);
            let shown = |off| {
                let mut v = Verts::default();
                build(&mut v, &p, 1.0, FEET, Show::All, 0.0, stone(), Gear { offhand: off, ..Gear::default() }, LIGHT, 0.0, false, &ModRender::none());
                v.solid.iter().map(|v| Vec3::from(v.pos)).collect::<Vec<_>>()
            };
            let (one, two) = (shown(None), shown(stone()));
            assert_eq!(two.len(), one.len() + ITEM, "多画副手那一件");
            let [main, off] = both(&two[two.len() - 2 * ITEM..]);
            // 朝 +Z 站着，右手在 −X
            let side = if left { 1.0 } else { -1.0 };
            assert!(main.x * side > 0.2 && off.x * side < -0.2, "左撇子 {left}：主手 {main}，副手 {off}");
        }
    });
}

// vanilla-extra-shields / 盾牌的样子：看的是画出来的那一叠，物品栏里的小人（没有模组的玩家数据）也一样
#[test]
fn the_raised_hand_blocks() {
    for left in [false, true] {
        for off in [false, true] {
            let mut p = player(left);
            let mut blocks = [false; 2];
            blocks[off as usize] = true;
            let arms = |p: &Player| {
                let h = pose(p, 1.0, 0.0, Arms { holding: [true; 2], blocks, swing_off: false }, false, &ModRender::none()).humanoid();
                [h.right_arm.x_rot, h.left_arm.x_rot]
            };
            let idle = arms(&p);
            p.holding = off as u8 + 1;
            let up = arms(&p);
            let arm = (left != off) as usize;
            assert!(up[arm] < idle[arm] - 0.5, "左撇子 {left}、副手 {off}：举着的那只抬起来，{idle:?} → {up:?}");
            assert_eq!(up[1 - arm], idle[1 - arm], "另一只照旧");
        }
    }
}

#[test]
fn the_arm_that_holds_or_swings_moves() {
    let arms = |left: bool, attack: f32, holding: [bool; 2], swing_off: bool| {
        let h = pose(&player(left), 1.0, attack, Arms { holding, swing_off, ..Arms::default() }, false, &ModRender::none()).humanoid();
        [h.right_arm.x_rot, h.left_arm.x_rot]
    };
    for left in [false, true] {
        let idle = arms(left, 0.0, [false; 2], false);
        for off in [false, true] {
            // 右臂 0，左臂 1
            let (this, other) = ((left != off) as usize, (left == off) as usize);
            let held = arms(left, 0.0, [!off, off], false);
            // 站着没走，只有最后加的那一点呼吸晃动（bobModelPart），两边一样
            assert!((held[this] - idle[this] + std::f32::consts::PI / 10.0).abs() < 1e-5, "拿着东西的胳膊抬起来：{idle:?} {held:?}");
            assert_eq!(held[other], idle[other], "空着的不动");
            let swung = arms(left, 0.3, [false; 2], off);
            assert!(idle[this] - swung[this] > 0.5, "挥的是这只：{idle:?} {swung:?}");
            assert!((idle[other] - swung[other]).abs() < 0.25, "另一只只跟着身体转一点：{idle:?} {swung:?}");
        }
    }
}

#[test]
fn others_see_the_main_hand_and_which_hand_swings() {
    let mut s = Stage::new();
    let yi = s.join("乙", DVec3::new(4.5, 64.0, 2.5));
    s.tick();
    s.tick();
    assert!(!s.copy(yi).unwrap().player.left_handed, "默认右手");
    for left in [true, false] {
        s.on(yi, |g, _| g.client.left_handed = left);
        s.tick();
        s.tick();
        assert_eq!(s.copy(yi).unwrap().player.left_handed, left);
    }
    for (event, off) in [(Event::SwingOff, true), (Event::Swing, false)] {
        s.on(yi, |g, _| g.hands_on.events.push(event));
        s.tick();
        let copy = s.copy(yi).unwrap();
        assert!(copy.swing.active && copy.swing.off == off, "挥的哪只手要对");
        for _ in 0..20 {
            s.tick();
        }
        assert!(!s.copy(yi).unwrap().swing.active, "前提：挥完了");
    }
}

#[test]
fn the_setting_reaches_the_player() {
    let mut c = Controller::new(FEET, GameMode::Survival);
    for (hand, left) in [(MainHand::Left, true), (MainHand::Right, false)] {
        c.apply_options(&Options { main_hand: hand, ..Default::default() });
        assert_eq!((c.game.client.left_handed, c.game.player.left_handed), (left, left));
    }
}