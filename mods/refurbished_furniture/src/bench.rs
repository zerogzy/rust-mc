//! 工作站、邮箱、邮筒、包裹、门垫。

use modapi::building::sim::place::Edits;
use modapi::components::{Patch, Tag as Nbt, apply, patch};
use modapi::dir::*;
use modapi::{BlockId, DVec3, IVec3, SavedStacks, Slot, Stack, reg};
use std::collections::HashMap;

use crate::home::*;
use crate::power::{Homes, touch};
use crate::shape::slots;
use crate::table::{Bench, recipes};

/// 一个邮箱最多排队多少个包裹；名字、附言最多几个字。
const QUEUE: usize = 32;
pub const NAME: usize = 32;
pub const NOTE: usize = 1024;

pub const MAT_W: usize = 14;
pub const MAT_H: usize = 10;
/// 门垫能用的颜色（0 = 透明）。
pub const MAT_COLORS: [u32; 16] = [
    0, 0x100A0A, 0x585E53, 0xA5A589, 0xEAE5D1, 0xDEC666, 0x97AB50, 0x516B38, 0x25150F, 0x522732, 0x9C323C, 0xC4663D, 0xE48D80, 0x6392AF, 0x2C3C6A, 0x2C1D34,
];

/// 按顺序从手头的材料里扣；返回每种够不够和总共用掉的。
pub fn consumed(b: &Bench, have: &HashMap<BlockId, u32>) -> (Vec<bool>, HashMap<BlockId, u32>) {
    let mut used: HashMap<BlockId, u32> = HashMap::new();
    let ok = b
        .need
        .iter()
        .map(|(ids, n)| {
            let mut left = *n;
            for i in ids {
                let u = used.entry(*i).or_default();
                let k = (have.get(i).copied().unwrap_or(0) - *u).min(left);
                *u += k;
                left -= k;
            }
            left == 0
        })
        .collect();
    (ok, used)
}

/// 工作站能用的格子：自己的，再加上四周的箱子。
fn supplies(e: &Edits, p: IVec3) -> Vec<(IVec3, usize)> {
    let mut v: Vec<(IVec3, usize)> = (0..slots(K::Workbench)).map(|i| (p, i)).collect();
    if !e.wired(p).is_some_and(|h| h.alone) {
        for d in [E, W, S, N] {
            let q = p + vec(d);
            if e.is_container(q) && kind(e.get(q)) != K::Workbench {
                v.extend(e.ports(q, opposite(d)));
            }
        }
    }
    v
}

/// 四周的箱子里有多少材料；关着“用旁边的箱子”时没有。
pub fn around(e: &Edits, p: IVec3) -> HashMap<BlockId, u32> {
    let mut n = HashMap::new();
    count(&mut n, supplies(e, p).into_iter().filter(|s| s.0 != p).filter_map(|(q, i)| e.lv.entities.get(&q)?.items.get(i).cloned().flatten()));
    n
}

/// 自己的格子和四周的箱子里一共有多少材料（用旧了的工具不算）。
pub fn nearby(e: &Edits, p: IVec3) -> HashMap<BlockId, u32> {
    let mut n = HashMap::new();
    count(&mut n, supplies(e, p).into_iter().filter_map(|(q, i)| e.lv.entities.get(&q)?.items.get(i).cloned().flatten()));
    n
}

/// 再加上玩家身上的。
pub fn stock(e: &Edits, p: IVec3, inv: &[Slot]) -> HashMap<BlockId, u32> {
    let mut n = nearby(e, p);
    count(&mut n, inv.iter().cloned().flatten());
    n
}

fn count(n: &mut HashMap<BlockId, u32>, of: impl Iterator<Item = Stack>) {
    for s in of.filter(|s| s.damage == 0) {
        *n.entry(s.id).or_default() += s.count as u32;
    }
}

/// 选中的配方；材料够、有电才有结果。
pub fn result(e: &Edits, p: IVec3, inv: &[Slot]) -> Slot {
    let h = e.wired(p)?;
    let b = recipes().bench.get((h.recipe as usize).checked_sub(1)?)?;
    (h.powered && consumed(b, &stock(e, p, inv)).0.iter().all(|&o| o)).then_some(b.out.clone())
}

/// 做一份：扣掉材料，返回成品。
pub fn make(e: &mut Edits, p: IVec3, inv: &mut [Slot]) -> Slot {
    let out = result(e, p, inv)?;
    let b = &recipes().bench[e.home(p).recipe as usize - 1];
    let mut need = consumed(b, &stock(e, p, inv)).1;
    let mut pull = |slot: &mut Slot| {
        let Some(s) = slot.clone() else { return false };
        let Some(n) = need.get_mut(&s.id).filter(|n| **n > 0 && s.damage == 0) else { return false };
        let k = (*n).min(s.count as u32);
        *n -= k;
        *slot = s.with(s.count - k as u8);
        true
    };
    let mut touched = Vec::new();
    for (q, i) in supplies(e, p) {
        if e.lv.entities.get_mut(&q).and_then(|b| b.items.get_mut(i)).is_some_and(&mut pull) {
            touched.push(q);
        }
    }
    inv.iter_mut().for_each(|s| {
        pull(s);
    });
    touched.into_iter().for_each(|q| e.inventory_changed(q));
    e.play(p.as_dvec3() + CENTER, "block.workbench.craft", 1.0, 1.0);
    e.flush();
    Some(out)
}

/// 给邮箱、门铃起名。
pub fn rename(e: &mut Edits, p: IVec3, name: &str) {
    if matches!(kind(e.get(p)), K::MailBox | K::Doorbell) {
        let name: String = name.chars().take(NAME).collect();
        // 打开时界面上写的也是它
        e.entity(p).title = modapi::building::sim::item::Name::new(&name);
        e.home(p).name = name;
    }
}

/// 所有邮箱：(位置, 名字)。
pub fn mailboxes(e: &Edits) -> Vec<(IVec3, String)> {
    e.lv.entities.iter().filter_map(|(p, b)| b.extra.get::<Home>().filter(|h| h.letters).map(|h| (*p, h.name.clone()))).collect()
}

/// 把邮筒里的东西打包寄给 `to` 那个邮箱。不成时返回提示的键（空的 = 不提示）。
pub fn send(e: &mut Edits, p: IVec3, to: IVec3, sender: &str, note: &str) -> Result<(), &'static str> {
    if kind(e.get(p)) != K::PostBox {
        return Err("");
    }
    let items: Vec<Stack> = e.entity(p).items.iter().cloned().flatten().collect();
    let Some(there) = e.peek(to).filter(|h| h.letters) else { return Err("") };
    if items.is_empty() {
        return Err("");
    }
    if there.queue.len() >= QUEUE {
        return Err("mail_box_limit");
    }
    let note: String = note.chars().take(NOTE).collect();
    e.home(to).queue.push(Parcel { from: sender.into(), note: note.trim().into(), items: SavedStacks(items) });
    e.entity(p).items.fill(None);
    e.analog_changed(p);
    e.flush();
    Ok(())
}

/// 有排队的包裹就塞进邮箱，竖起小旗。
pub fn tick_mail(e: &mut Edits, p: IVec3, id: BlockId) {
    if e.home(p).queue.is_empty() {
        return;
    }
    if let Some(i) = e.entity(p).items.iter().position(|x| x.is_none()) {
        let s = wrap(&e.home(p).queue.remove(0));
        *e.slot(p, i) = s;
        e.set(p, withb(id, "enabled", true));
        e.analog_changed(p);
    }
}

// ---------------- 物品上带的东西 ----------------

/// 模组写在物品上的都在这一格里。
const PARCEL: &str = "refurbished_furniture:package";
const DATA: &str = "minecraft:custom_data";
const IMAGE: &str = "refurbished_furniture:door_mat";

fn read(s: &Stack, key: &str) -> Option<String> {
    match patch(s.comps()).get(DATA)?.as_ref()?.as_compound()?.get(key)? {
        Nbt::String(v) => Some(v.clone()),
        _ => None,
    }
}

/// 写在物品上；`custom_data` 里别人的不动。
fn write(s: &mut Stack, key: &str, value: String) {
    let mut data = patch(s.comps()).get(DATA).and_then(|t| t.as_ref()?.as_compound()).cloned().unwrap_or_default();
    data.insert(key.into(), Nbt::String(value));
    let more: Patch = [(DATA.to_string(), Some(Nbt::Compound(data)))].into();
    apply(s, &more);
}

/// 包成一个包裹。
pub fn wrap(p: &Parcel) -> Slot {
    let mut s = Stack::named("refurbished_furniture:package", 1)?;
    write(&mut s, PARCEL, serde_json::json!({"from": p.from, "note": p.note}).to_string());
    s.set_contents(p.items.0.iter().cloned().map(Some).collect());
    Some(s)
}

pub fn unwrap(s: &Stack) -> Option<Parcel> {
    let mut p: Parcel = serde_json::from_str(&read(s, PARCEL)?).ok()?;
    // 旧包裹仍从附言旁读出物品，新包裹随容器组件传输。
    if !s.contents().is_empty() {
        p.items = SavedStacks(s.contents().iter().flatten().cloned().collect());
    }
    Some(p)
}

/// 拆包裹：里面的东西都掉出来。
pub fn open_package(e: &mut Edits, at: DVec3, s: &Stack) {
    for s in unwrap(s).map_or_else(Vec::new, |p| p.items.0) {
        e.toss(at + DVec3::Y * 0.5, 0.1, s);
    }
    let pitch = 0.9 + 0.2 * e.float();
    e.play(at, "item.package.open", 1.0, pitch);
}

/// 门垫物品上的画；没画过、写得不对的是 None。一个字母一格（a = 透明）。
pub fn image_of(s: &Stack) -> Option<Vec<u8>> {
    let v: Vec<u8> = read(s, IMAGE)?.bytes().map(|b| b.wrapping_sub(b'a')).collect();
    painted(&v).then_some(v)
}

/// 是一张画：大小对，颜色都有。
pub fn painted(v: &[u8]) -> bool {
    v.len() == MAT_W * MAT_H && v.iter().all(|c| (*c as usize) < MAT_COLORS.len())
}

/// 带着画的门垫。
pub fn mat(image: &[u8]) -> Slot {
    let mut s = Stack::named("refurbished_furniture:door_mat", 1)?;
    if painted(image) {
        write(&mut s, IMAGE, image.iter().map(|c| (b'a' + c) as char).collect());
    }
    Some(s)
}

/// 门垫画好了；画过的不能再改。
pub fn paint(e: &mut Edits, p: IVec3, image: &[u8]) {
    if kind(e.get(p)) == K::Mat && painted(image) && e.home(p).image.is_empty() {
        e.home(p).image = image.to_vec();
    }
}

/// 拆掉家具之前：线都拆了，还没进邮箱的包裹掉出来。
pub fn removed(e: &mut Edits, p: IVec3, id: BlockId) {
    let Some(h) = e.peek(p).cloned() else { return };
    for s in h.queue.iter().filter_map(wrap) {
        e.pop(p, s);
    }
    for l in h.links {
        crate::power::unlink(e, p, l.into());
    }
    if h.node > 0 {
        touch(e);
    }
    debug_assert!(reg().block(id).name.starts_with(NS));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 物品上写坏了的画当没画过：别人发来的物品什么都可能写着。
    #[test]
    fn bad_images_are_no_images() {
        crate::testkit::install();
        let size = MAT_W * MAT_H;
        let with = |image: Vec<u8>| {
            let mut s = Stack::named("refurbished_furniture:door_mat", 1).unwrap();
            write(&mut s, IMAGE, image.iter().map(|c| (b'a' + c) as char).collect());
            image_of(&s)
        };
        assert_eq!(with(vec![15; size]), Some(vec![15; size]), "前提：第 15 种颜色有");
        assert_eq!(with(vec![16; size]), None, "没有第 16 种颜色");
        assert_eq!(with(vec![1; size - 1]), None, "画小了");
        assert_eq!(image_of(&mat(&vec![16; size]).unwrap()), None);
    }

    /// 画过的和没画过的放一起，得到两张一样的；两张都画过、都没画过不行。
    #[test]
    fn copies_a_mat() {
        crate::testkit::install();
        let image: Vec<u8> = (0..MAT_W * MAT_H).map(|i| (i % 16) as u8).collect();
        let (drawn, blank) = (mat(&image), Stack::named("refurbished_furniture:door_mat", 1));
        let craft = |a: Slot, b: Slot| sim::rules::rules().craft(&[a, None, b, None], 2);
        for out in [craft(drawn.clone(), blank.clone()), craft(blank.clone(), drawn.clone())] {
            let out = out.expect("合得出来");
            assert_eq!((out.count, image_of(&out)), (2, Some(image.clone())));
        }
        assert!(craft(drawn.clone(), drawn).is_none() && craft(blank.clone(), blank).is_none());
    }
}
