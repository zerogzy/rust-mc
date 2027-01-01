//! 场景测试：方块、物品、红石（`specs/cc-system-devices` 的「系统电脑方块」）。

use crate::rig::{AT, FEET, Rig, block, st};
use cc_system_devices::host::{item_state, set_item_state, unit};
use glam::IVec3;
use sim::item::Stack;
use world::{AIR, reg};

/// 地上和身上的电脑，都拿走。
fn loose(r: &mut Rig) -> Vec<Stack> {
    r.tick();
    let mut v: Vec<Stack> = r.g.drops.list.drain(..).map(|d| d.stack).collect();
    v.extend(r.g.inv.items.iter_mut().filter_map(Option::take));
    v
}

// cc-system-devices / 系统电脑方块 / 创造模式拆掉、中键
#[test]
fn 拆掉和中键() {
    let mut r = Rig::new();
    let b = AT + IVec3::X * 2;
    r.put("cc_system_devices:system_computer", b);
    let pick = |r: &Rig, p| sim::behavior::of_state(r.at(p)).unwrap().get_clone_item_stack(r.at(p), r.g.lv.entities.get(&p)).unwrap();
    // 没开过机（没编号）：中键是普通的，创造拆掉什么都不掉
    assert_eq!(item_state(&pick(&r, b)).0, None);
    r.edit(|e| e.dig_quiet(b, None, true));
    assert!(loose(&mut r).is_empty());
    // 开过机：中键带编号，创造拆掉也掉一个带编号的
    let id = r.open();
    assert_eq!(item_state(&pick(&r, AT)).0, Some(id));
    r.edit(|e| e.dig_quiet(AT, None, true));
    let got = loose(&mut r);
    assert_eq!(got.iter().map(|s| (s.name(), s.count, item_state(s).0)).collect::<Vec<_>>(), [("cc_system_devices:system_computer", 1, Some(id))]);
    // 界面跟着关掉
    assert!(r.page.is_none(), "拆了界面就关");
}

// cc-system-devices / 系统电脑方块 / 拆了再放：还是那一台；mod-block-hooks / 掉落和中键照方块实体 / 带着数据掉落
#[test]
fn 拆了再放() {
    let mut r = Rig::new();
    let id = r.open();
    r.edit(|e| e.dig_quiet(AT, None, false));
    let got = loose(&mut r);
    assert_eq!(got.iter().map(|s| item_state(s).0).collect::<Vec<_>>(), [Some(id)]);
    assert_eq!(r.at(AT), AIR);
    r.g.inv.items[r.g.inv.selected] = Some(got[0].clone());
    r.g.player.pos = FEET;
    let hit = sim::collide::BlockHit { pos: AT - IVec3::Y, normal: IVec3::Y, point: AT.as_dvec3() + glam::DVec3::new(0.5, 0.0, 0.5), inside: false };
    r.g.act(game::Action::UseItemOn { hit }, &mut r.w);
    r.tick();
    assert_eq!(r.edit(|e| unit(e, AT).and_then(|u| u.id)), Some(id));
    assert!(reg().is(r.at(AT), "facing", "north"), "正面朝着放的人");
}

// cc-system-devices / 系统电脑方块 / 红石进出；mod-block-hooks / 模组方块给红石 / 给一面红石
#[test]
fn 红石进出() {
    let mut r = Rig::new();
    // 正面朝北：背面是南，左右照电脑自己的
    let (back, side, up) = (AT + IVec3::Z, AT + IVec3::X, AT + IVec3::Y);
    r.put("redstone_lamp", back);
    r.put("redstone_lamp", side);
    r.write(0, "io.lua", "rs.setOutput('back', true) while true do print(rs.getInput('top') and 'high' or 'low') os.pullEvent('redstone') end");
    r.open();
    r.types("io");
    r.enter();
    r.line("low");
    r.shows("灯亮", |r| reg().is(r.at(back), "lit", "true"));
    assert!(reg().is(r.at(side), "lit", "false"), "没给的那一面不亮");
    r.put("redstone_block", up);
    r.line("high");
    assert_eq!(r.at(up), block("redstone_block"));
}

// cc-system-devices / 口袋电脑 / 物品带着编号和开没开
#[test]
fn 物品上的编号() {
    let _r = Rig::new();
    let mut s = st("cc_system_devices:system_pocket_computer").unwrap();
    assert_eq!(item_state(&s), (None, false));
    set_item_state(&mut s, 7, true);
    assert_eq!(item_state(&s), (Some(7), true));
    set_item_state(&mut s, 7, false);
    assert_eq!(item_state(&s), (Some(7), false));
}
