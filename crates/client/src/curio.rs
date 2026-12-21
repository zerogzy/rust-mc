//! 饰品栏（Curios）：背上、腰上、三个护符格，WarBorn 的手臂、腿部、吉利服三格。只有放得进东西的格子，别的没有。
//! 背上：鞘翅、枪、背包、电子战背包；腰上：能单手拿的枪；护符：指南针、时钟、地图——戴着就直接显示在屏幕上；
//! 手臂、腿部：绷带；吉利服：兜帽、上衣、裤子（叠在盔甲外面）。

use glam::{Mat4, Vec3};
use world::BlockId;

use crate::blockitem::{Solid, Verts};
use crate::gui::{Gui, canvas::Canvas};
use crate::guns::data::gun_of;
use crate::inventory::{Inventory, Slot, Stack};
use crate::things::{Maps, SPAWN};

pub const BACK: usize = 0;
pub const BELT: usize = 1;
pub const CHARM: std::ops::Range<usize> = 2..5;
pub const ARMS: usize = 5;
pub const LEGS: usize = 6;
pub const HOOD: usize = 7;
pub const TOP: usize = 8;
pub const PANTS: usize = 9;
pub const COUNT: usize = 10;

/// 格子的名字（贴图、文字都用它）。
pub fn name(k: usize) -> &'static str {
    ["back", "belt", "charm", "charm", "charm", "arms", "legs", "ghillie_hood", "ghillie_top", "ghillie_pants"][k]
}

/// CuriosMenu.setPage：每列最多 8 格，列数 = ⌈格数 / 8⌉，一行一行横着填；面板宽 14 + 18 × 列数。
pub const COLUMNS: usize = COUNT.div_ceil(8);
pub const ROWS: usize = COUNT.div_ceil(COLUMNS);

/// 第 k 格在物品栏界面里的位置（相对界面左上角；在界面左边，负的）。
pub fn spot(k: usize) -> (f32, f32) {
    let width = 14.0 + 18.0 * COLUMNS as f32;
    ((k % COLUMNS) as f32 * 18.0 + 7.0 - width, 8.0 + 18.0 * (k / COLUMNS) as f32)
}

/// 面板最左边（相对界面左上角）。
pub fn left() -> f32 {
    -33.0 - (COLUMNS as f32 - 1.0) * 18.0
}

#[derive(Clone)]
pub struct Curios {
    pub slots: [Slot; COUNT],
    /// 小眼睛关掉的：戴着但不显示。
    pub hidden: [bool; COUNT],
}

impl Default for Curios {
    fn default() -> Self {
        Self { slots: [None; COUNT], hidden: [false; COUNT] }
    }
}

fn elytra(s: &Stack) -> bool {
    s.name() == "elytra"
}

pub fn fits(k: usize, id: BlockId) -> bool {
    let n = sim::item::name(id);
    match k {
        BACK => n == "elytra" || gun_of(id).is_some() || sim::backpack::is_backpack(id) || crate::warborn::fits_curio(BACK, id),
        BELT => gun_of(id).is_some_and(|g| g.dual || g.pistol),
        ARMS | LEGS | HOOD | TOP | PANTS => crate::warborn::fits_curio(k, id),
        _ => matches!(n, "compass" | "clock" | "filled_map"),
    }
}

/// 提示里的“栏位: …”。
pub fn line(gui: &Gui, id: BlockId) -> Option<String> {
    let l: Vec<String> = [BACK, BELT, CHARM.start, ARMS, LEGS, HOOD, TOP, PANTS].into_iter().filter(|&k| fits(k, id)).map(|k| gui.tr(&format!("curios.identifier.{}", name(k)))).collect();
    (!l.is_empty()).then(|| format!("§6{} §e{}", gui.tr("curios.tooltip.slot"), l.join(", ")))
}

pub fn png(name: &str) -> Option<assets::Rgba> {
    let b: &[u8] = match name {
        "button" => include_bytes!("../data/curios/button.png"),
        "button_highlighted" => include_bytes!("../data/curios/button_highlighted.png"),
        "inventory" => include_bytes!("../data/curios/inventory.png"),
        "back" => include_bytes!("../data/curios/empty_back_slot.png"),
        "belt" => include_bytes!("../data/curios/empty_belt_slot.png"),
        "charm" => include_bytes!("../data/curios/empty_charm_slot.png"),
        // 没写图标的格子用 Curios 默认的
        "arms" | "legs" | "ghillie_hood" | "ghillie_top" | "ghillie_pants" => include_bytes!("../data/curios/empty_curio_slot.png"),
        _ => return None,
    };
    assets::decode_png(b).ok()
}

pub fn lang(zh: bool) -> &'static str {
    if zh { include_str!("../data/curios/zh.json") } else { include_str!("../data/curios/en.json") }
}

/// 身上看得见的。
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Gear {
    pub wings: bool,
    /// 背上、腰上的枪。
    pub guns: [Option<(BlockId, u32)>; 2],
    /// 背着的精妙背包：(物品, tag, 离背多远)。
    pub backpack: Option<(BlockId, u32, f32)>,
    /// 穿着的 WarBorn 护甲、绷带、吉利服、电子战背包。
    pub warborn: crate::warborn::Wear,
    /// 夜视仪动画放了几刻。
    pub nvg_age: f32,
    /// 戴着森罗的草帽：Some(带花)。
    pub hat: Option<bool>,
    /// 胸口挂着森罗酒馆的彩灯串（StringLightsLayer）。
    pub lights: Option<BlockId>,
    /// 穿着的屠宰工艺衣服（0 脚 1 腿 2 胸 3 头）。
    pub butcher: [Option<BlockId>; 4],
}

impl Inventory {
    /// 飞的时候用的那副鞘翅：背饰格优先，坏了就看胸口那格。
    pub fn wings(&mut self) -> Option<&mut Slot> {
        let good = |s: &Slot| s.is_some_and(|s| elytra(&s) && !s.broken());
        [&mut self.curios.slots[BACK], &mut self.armor[2]].into_iter().find(|s| good(s))
    }

    pub fn gear(&self) -> Gear {
        let c = &self.curios;
        let gun = |k: usize| c.slots[k].filter(|s| !c.hidden[k] && gun_of(s.id).is_some()).map(|s| (s.id, s.tag));
        let back = c.slots[BACK].is_some_and(|s| elytra(&s) && !c.hidden[BACK]);
        Gear { wings: back || self.armor[2].is_some_and(|s| elytra(&s)), guns: [gun(BACK), gun(BELT)], backpack: self.worn_backpack(), warborn: crate::warborn::wear(self), nvg_age: 1e6, hat: self.armor[3].and_then(|s| crate::warborn::straw_hat(s.id)), lights: self.armor[2].map(|s| s.id).filter(|&id| crate::warborn::string_lights(id)), butcher: self.armor.map(|s| s.map(|s| s.id)) }
    }

    /// 背上画哪个背包（PlayerInventoryProvider.getBackpackFromRendered：先饰品栏，再胸甲栏）。
    /// 饰品栏的背包，胸口又穿着东西就离背远一点（BackpackLayerRenderer：−0.35，平常 −0.3）。
    pub fn worn_backpack(&self) -> Option<(BlockId, u32, f32)> {
        let c = &self.curios;
        let pack = |s: &Slot| s.filter(|s| sim::backpack::is_backpack(s.id));
        if let Some(s) = pack(&c.slots[BACK]).filter(|_| !c.hidden[BACK]) {
            return Some((s.id, s.tag, if self.armor[2].is_some() { -0.35 } else { -0.3 }));
        }
        pack(&self.armor[2]).map(|s| (s.id, s.tag, -0.3))
    }

    /// 右键穿鞘翅：背上空着（或者就是鞘翅）就戴背上，背着枪就穿胸口。返回换下来的。
    pub fn wear_wings(&mut self, s: Stack) -> Slot {
        let back = &mut self.curios.slots[BACK];
        let to = if back.is_none_or(|b| elytra(&b)) { back } else { &mut self.armor[2] };
        to.replace(s)
    }

    /// 手里的和第 k 格的枪对调：拔出来 / 收回去。手里是别的东西就先找个空的快捷格，没有就把它塞回背包。
    /// 返回 false = 没地方放。
    pub fn draw(&mut self, k: usize) -> bool {
        let held = self.items[self.selected];
        let gun = held.is_some_and(|s| fits(k, s.id) && gun_of(s.id).is_some());
        if gun || held.is_none() {
            std::mem::swap(&mut self.items[self.selected], &mut self.curios.slots[k]);
            return true;
        }
        if self.curios.slots[k].is_none() {
            return true;
        }
        if let Some(n) = (0..9).map(|i| (self.selected + i) % 9).find(|&i| self.items[i].is_none()) {
            self.selected = n;
        } else if let Some(n) = (9..36).find(|&i| self.items[i].is_none()) {
            self.items.swap(self.selected, n);
        } else {
            return false;
        }
        self.items[self.selected] = self.curios.slots[k].take();
        true
    }
}

/// 画背上、腰上的枪。body = 身体部件 → 世界（相对相机）。
pub fn worn(out: &mut Verts, body: &Mat4, gear: &Gear, light: [f32; 2]) {
    let turn = |x: f32, y: f32, z: f32| Mat4::from_rotation_z(z.to_radians()) * Mat4::from_rotation_y(y.to_radians()) * Mat4::from_rotation_x(x.to_radians());
    // 身体部件 y 朝下、−x 是右手边、+z 是背后（单位：格）
    let at = [
        Mat4::from_translation(Vec3::new(0.0, 0.36, 0.2)) * turn(0.0, 0.0, 45.0),
        Mat4::from_translation(Vec3::new(-0.3, 0.72, 0.0)) * turn(0.0, 90.0, 0.0) * turn(0.0, 0.0, -60.0),
    ];
    if let Some((id, tag, z)) = gear.backpack
        && let Some(p) = crate::blockitem::paint(id, tag, true)
    {
        // BackpackLayerRenderer.translateRotateAndScale：身体骨骼 → 转 Y180、Z180 → 平移 (0, −0.25, z)；WORN 摆法是原样，再挪到中心
        let m = *body * Mat4::from_rotation_x(std::f32::consts::PI) * Mat4::from_translation(Vec3::new(0.0, -0.25, z)) * Mat4::from_translation(Vec3::splat(-0.5));
        crate::blockitem::emit_paint(out, &p, &m, &Mat4::IDENTITY, light, false);
    }
    // StringLightsLayer：身体骨骼 → (0, −0.1875, −0.4375) → 转 Y180 → 缩放 (−0.625, −0.625, 0.625) → 物品的 head 摆法
    if let Some(look) = gear.lights.and_then(|id| crate::blockitem::paint(id, 0, false)) {
        let head = world::visual::Display { rot: [0.0, -180.0, 0.0], trans: [0.0, -12.25, -1.0], scale: [1.0; 3] };
        let m = *body * Mat4::from_translation(Vec3::new(0.0, -0.1875, -0.4375)) * Mat4::from_rotation_y(std::f32::consts::PI) * Mat4::from_scale(Vec3::new(-0.625, -0.625, 0.625)) * crate::blockitem::display(&head, false);
        crate::blockitem::emit_paint(out, &look, &m, &Mat4::IDENTITY, light, false);
    }
    for (g, at) in gear.guns.iter().zip(at) {
        let Some((id, tag)) = *g else { continue };
        let at = *body * at * Mat4::from_scale(Vec3::new(1.0, -1.0, -1.0)) * crate::guns::view::side(id);
        out.solids.push(Solid { id, tag, at, light });
    }
}

/// 戴着的地图、指南针、时钟直接显示在左上角。
pub fn hud(g: &mut Gui, cv: &mut Canvas, inv: &Inventory, now: f64, lv: &sim::level::Level, maps: &mut Maps, p: &sim::player::Player, top: f32) {
    let mut y = top;
    for k in CHARM {
        let Some(s) = inv.curios.slots[k].filter(|_| !inv.curios.hidden[k]) else { continue };
        if s.name() == "filled_map" {
            const N: f32 = 64.0;
            let Some(m) = lv.map(s.tag) else { continue };
            let Some(r) = maps.rect(g, s.tag, m) else { continue };
            cv.fill(3.0, y, N + 7.0, y + N + 4.0, 0xFF5B_4632);
            cv.fill(4.0, y + 1.0, N + 6.0, y + N + 3.0, 0xFFD6_BE96);
            cv.blit(r, 5.0, y + 2.0, N, N);
            if let Some(([mx, my], _, off)) = m.marker(p.pos, p.y_rot) {
                let [x, v] = [5.0 + (mx + 64.0) * N / 128.0, y + 2.0 + (my + 64.0) * N / 128.0].map(|v| v * cv.scale);
                let k = if off { 0.5 } else { 0.75 } * cv.scale;
                crate::map::arrow(g, cv, x, v, p.y_rot, k);
            }
            y += N + 7.0;
            continue;
        }
        let t = if s.name() == "compass" {
            let d = ((p.y_rot + 22.5).rem_euclid(360.0) / 45.0) as usize % 8;
            let far = glam::DVec2::new(p.pos.x - SPAWN.x, p.pos.z - SPAWN.z).length();
            let dirs = g.tr("curios.dirs");
            g.tr("curios.home").replacen("%s", dirs.split(',').nth(d).unwrap_or(""), 1).replacen("%s", &format!("{far:.0}"), 1)
        } else {
            // 第 0 刻是早上 6 点
            let m = ((now + 6000.0).rem_euclid(24000.0) * 0.06) as u32;
            let day = ((now + 6000.0) / 24000.0).floor() as i64 + 1;
            g.tr("curios.day").replacen("%s", &day.to_string(), 1).replacen("%s", &format!("{:02}:{:02}", m / 60, m % 60), 1)
        };
        let w = g.text_width(&t);
        cv.fill(3.0, y, w + 27.0, y + 18.0, 0x6010_1010);
        g.item(cv, s, 4.0, y + 1.0, 0.0);
        g.text(cv, &t, 23.0, y + 5.0, 0xFFFF_FFFF, true);
        y += 20.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_and_wings() {
        let st = |n: &str| Stack::named(n, 1).unwrap();
        let [ak, pistol] = ["ak47", "glock17"].map(|n| world::blocks::reg().item(n).unwrap_or_else(|| panic!("{n}")));
        assert!(fits(BACK, ak) && !fits(BELT, ak) && fits(BELT, pistol) && fits(BACK, pistol) && !fits(2, ak));
        assert!(fits(2, st("clock").id) && fits(4, st("compass").id) && !fits(BACK, st("clock").id));
        let mut inv = Inventory::default();
        assert!(inv.wear_wings(st("elytra")).is_none());
        assert!(inv.gear().wings && inv.wings().is_some());
        inv.curios.hidden[BACK] = true;
        assert!(!inv.gear().wings && inv.wings().is_some(), "藏起来照样能飞");
        // 背着枪：鞘翅穿胸口
        inv.curios = Curios::default();
        inv.curios.slots[BACK] = Some(Stack::new(ak, 1));
        inv.wear_wings(st("elytra"));
        assert!(inv.armor[2].is_some() && inv.gear().wings && inv.gear().guns[0].is_some());
    }

    #[test]
    fn drawing() {
        let gun = |n: &str| Some(Stack::new(world::blocks::reg().item(n).unwrap(), 1));
        let stone = Some(Stack::new(world::STONE, 3));
        let mut inv = Inventory::default();
        inv.curios.slots[BACK] = gun("ak47");
        inv.items[0] = stone;
        // 拔到旁边的空格，再按一下收回去
        assert!(inv.draw(BACK) && inv.selected == 1 && inv.items[1] == gun("ak47") && inv.curios.slots[BACK].is_none());
        assert!(inv.draw(BACK) && inv.items[1].is_none() && inv.curios.slots[BACK] == gun("ak47"));
        // 快捷栏满：手里的挪进背包
        inv.items[..9].fill(stone);
        assert!(inv.draw(BACK) && inv.items[1] == gun("ak47") && inv.items[9] == stone);
        // 全满：不动
        let mut full = Inventory::default();
        full.items.fill(stone);
        full.curios.slots[BACK] = gun("ak47");
        assert!(!full.draw(BACK) && full.curios.slots[BACK] == gun("ak47") && full.items[0] == stone);
        // 长枪挂不到腰上
        let mut inv = Inventory::default();
        inv.items[0] = gun("ak47");
        assert!(inv.draw(BELT) && inv.items[0] == gun("ak47") && inv.curios.slots[BELT].is_none());
    }
}
