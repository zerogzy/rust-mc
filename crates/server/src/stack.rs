//! 物品堆在网上的样子（openspec 变更 net-id-tables，design.md D1、D2、D4）。两端都用这一份。
//!
//! `Stack` 的 `title`、`comps`、`tag` 大多是本进程表里的编号，另一个进程的同一个编号是别的东西，所以这里写内容，
//! 收到以后登记进自己的表、换成自己的编号。照原版 `ItemStack.STREAM_CODEC`：只写和默认不一样的，内容都放在组件里。

use game::guns::stack as gun;
use game::stored::{TagKind, kind};
use protocol::game::types::{ITEM_STACK, ItemStack};
use protocol::{ByteReader, CodecError, FriendlyByteBuf, StreamCodec};
use sim::backpack::{self, Look, PACK_MASK};
use sim::item::{Burst, Firework, Slot, Stack, firework, firework_id, title_id, title_text};
use sim::level::Level;
use sim::tech::{ItemData, data_from_text, data_text, item_data};
use sim::{components, furniture};
use std::sync::LazyLock;
use world::Identifier;
use world::blocks::reg;

/// 一个物品堆最多带几份世界里的内容。
pub const MAX_INSIDE: usize = 64;
/// 一份内容最多几格。
const MAX_SLOTS: usize = 1024;
/// 文字最多多长。
const MAX_TEXT: usize = 1 << 18;
/// 烟花最多几颗星、一颗星最多几种颜色。
const MAX_BURSTS: usize = 256;
/// 枪的配件最多套几层。
const MAX_PARTS: usize = 16;

struct Names {
    damage: Identifier,
    title: Identifier,
    patch: Identifier,
    firework: Identifier,
    gun: Identifier,
    door_mat: Identifier,
    tech: Identifier,
    pack_colors: Identifier,
    pack_look: Identifier,
    tag: Identifier,
    inside: Identifier,
}

static NAMES: LazyLock<Names> = LazyLock::new(|| {
    let of = |n: &str| Identifier::of("rust_mc", n).expect("合法的名字");
    Names {
        damage: of("damage"),
        title: of("title"),
        patch: of("patch"),
        firework: of("firework"),
        gun: of("gun"),
        door_mat: of("door_mat"),
        tech: of("tech"),
        pack_colors: of("pack_colors"),
        pack_look: of("pack_look"),
        tag: of("tag"),
        inside: of("inside"),
    }
});

/// 登记组件的名字。服务端读客户端发来的东西时只认登记过的名字，所以开始收包之前要调。
pub fn init() {
    LazyLock::force(&NAMES);
}

/// 读出来的物品堆，和跟着它来的、不在 `Stack` 里的东西。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Read {
    pub stack: Slot,
    /// 潜影盒这类里面的东西：(服务端 `Level::packs` 的第几份 + 1, 每一格)。
    pub inside: Vec<(u32, Vec<Slot>)>,
    /// 精妙背包现在的外观。
    pub look: Option<Look>,
}

fn bad(why: impl Into<String>) -> CodecError {
    CodecError::new(why)
}

// ---------------------------------------------------------------- 写

/// 判断要不要重发时，比上次写出来的，不比 `Stack`：背包的外观变了，`Stack` 不变。
pub fn write(s: &Stack, lv: &Level) -> ItemStack {
    let n = &*NAMES;
    let mut out = plain(s);
    if kind(s) == TagKind::Backpack {
        let look = backpack::look(s.tag);
        if look != Look::default() {
            put(&mut out, n.pack_look, |o| write_look(o, &look));
        }
    }
    let inside = inside(s, lv);
    if !inside.is_empty() {
        put(&mut out, n.inside, |o| {
            o.write_count(inside.len())?;
            for &i in &inside {
                let items = &lv.packs[i as usize - 1];
                o.write_var_int(i as i32);
                o.write_count(items.len())?;
                for s in items {
                    ITEM_STACK.encode(o, &s.map_or(ItemStack::EMPTY, |s| plain(&s)))?;
                }
            }
            Ok(())
        });
    }
    out
}

/// 物品指着世界里第几份内容；没有是 `None`。
///
/// 用包号的物品十几种，任何热食也是，列名单会漏。所以反过来：不是别的用法就当是，猜错了只是多发几个字节。
fn pack_of(s: &Stack, lv: &Level) -> Option<u32> {
    let i = match kind(s) {
        TagKind::Number if s.name() != "filled_map" && backpack::upgrade_info(s.id).is_none() => s.tag,
        TagKind::Tech => match item_data(s.tag) {
            Some(ItemData::Mek(c)) => c.pack,
            _ => 0,
        },
        _ => 0,
    };
    (1..=lv.packs.len()).contains(&(i as usize)).then_some(i)
}

/// 这件物品用到的每一份内容，里面的物品用到的也算，每份一次。
fn inside(s: &Stack, lv: &Level) -> Vec<u32> {
    let mut list: Vec<u32> = pack_of(s, lv).into_iter().collect();
    let mut at = 0;
    while at < list.len() {
        for s in lv.packs[list[at] as usize - 1].iter().flatten() {
            if let Some(i) = pack_of(s, lv)
                && list.len() < MAX_INSIDE
                && !list.contains(&i)
            {
                list.push(i);
            }
        }
        at += 1;
    }
    list
}

/// 写不下的组件不写，留一条警告；别的照发。
fn put(out: &mut ItemStack, name: Identifier, f: impl FnOnce(&mut FriendlyByteBuf) -> Result<(), CodecError>) {
    let mut o = FriendlyByteBuf::new();
    match f(&mut o) {
        Ok(()) => out.components.push((name, o.into_vec().into())),
        Err(e) => world::log::warn(format!("物品的 {name} 写不成包：{}", e.0)),
    }
}

/// 物品自己的，不带世界里的内容。只给看个样子的（效果里的物品）用它，别的用 [`write`]。
pub fn plain(s: &Stack) -> ItemStack {
    let n = &*NAMES;
    // 万一是方块的别的状态，写成它的物品，不然对面会断开
    let mut out = ItemStack::new(reg().item_id(s.id).unwrap_or(s.id), s.count as i32);
    let out_ = &mut out;
    if s.damage != 0 {
        put(out_, n.damage, |o| {
            o.write_var_int(s.damage as i32);
            Ok(())
        });
    }
    if s.title != 0 {
        put(out_, n.title, |o| o.write_utf_max(title_text(s.title), MAX_TEXT));
    }
    if s.comps != 0 {
        put(out_, n.patch, |o| o.write_utf_max(&components::save(s.comps), MAX_TEXT));
    }
    if s.tag == 0 {
        return out;
    }
    match kind(s) {
        TagKind::Firework => put(out_, n.firework, |o| write_firework(o, firework(s.tag))),
        TagKind::Gun => put(out_, n.gun, |o| o.write_utf_max(&gun::write(&gun::build(s)), MAX_TEXT)),
        TagKind::Mat => put(out_, n.door_mat, |o| o.write_byte_array(&furniture::mat_image(s.tag))),
        TagKind::Tech => put(out_, n.tech, |o| o.write_utf_max(&data_text(s.tag), MAX_TEXT)),
        TagKind::Backpack => {
            if s.tag >> 20 != 0 {
                put(out_, n.pack_colors, |o| {
                    backpack::colors(s.tag).iter().for_each(|c| o.write_int(*c as i32));
                    Ok(())
                });
            }
            if s.tag & PACK_MASK != 0 {
                put(out_, n.tag, |o| number(o, s.tag & PACK_MASK));
            }
        }
        TagKind::Number => put(out_, n.tag, |o| number(o, s.tag)),
    }
    out
}

/// 把物品写进别的包里。写不下的话只写是什么、几个，留一条警告。
pub fn encode(i: &ItemStack) -> Vec<u8> {
    let mut o = FriendlyByteBuf::new();
    if let Err(e) = ITEM_STACK.encode(&mut o, i) {
        world::log::warn(format!("物品 {} 写不成包：{}", i.item, e.0));
        o = FriendlyByteBuf::new();
        let _ = ITEM_STACK.encode(&mut o, &ItemStack::new(i.item, i.count));
    }
    o.into_vec()
}

/// 读 [`plain`] 写的一件物品，空的和带着内容的都不收。
pub fn read_plain(r: &mut ByteReader) -> Result<Stack, CodecError> {
    slot(r)?.ok_or_else(|| bad("该有物品的地方是空的"))
}

fn number(o: &mut FriendlyByteBuf, n: u32) -> Result<(), CodecError> {
    o.write_var_int(n as i32);
    Ok(())
}

fn write_firework(o: &mut FriendlyByteBuf, f: &Firework) -> Result<(), CodecError> {
    let count = |o: &mut FriendlyByteBuf, n: usize| if n > MAX_BURSTS { Err(bad(format!("烟花的星或颜色有 {n} 个"))) } else { o.write_count(n) };
    o.write_byte(f.flight);
    count(o, f.bursts.len())?;
    for b in &f.bursts {
        o.write_byte(b.shape);
        for list in [&b.colors, &b.fade] {
            count(o, list.len())?;
            list.iter().for_each(|c| o.write_int(*c as i32));
        }
        o.write_bool(b.trail);
        o.write_bool(b.twinkle);
    }
    Ok(())
}

fn write_look(o: &mut FriendlyByteBuf, l: &Look) -> Result<(), CodecError> {
    for t in l.tanks {
        o.write_bool(t.is_some());
        if let Some((fluid, full)) = t {
            o.write_byte(fluid);
            o.write_float(full);
        }
    }
    o.write_bool(l.forever);
    let (s, turn, out) = l.shown.map_or((ItemStack::EMPTY, 0, 0), |(s, turn, out)| (plain(&s), turn, out));
    ITEM_STACK.encode(o, &s)?;
    o.write_byte(turn);
    o.write_byte(out as u8);
    Ok(())
}

// ---------------------------------------------------------------- 读

/// 对方发来的，什么都可能有：不对的都是错误，不猜。
pub fn read(i: &ItemStack) -> Result<Read, CodecError> {
    let mut out = Read::default();
    if !i.is_empty() {
        out.stack = Some(one(i, Some((&mut out.inside, &mut out.look)))?);
    }
    Ok(out)
}

fn slot(r: &mut ByteReader) -> Result<Slot, CodecError> {
    let i = ITEM_STACK.decode(r)?;
    if i.is_empty() { Ok(None) } else { one(&i, None).map(Some) }
}

type Extra<'a> = (&'a mut Vec<(u32, Vec<Slot>)>, &'a mut Option<Look>);

/// `extra` 是 `None` 时是别的物品里面的，不许再带内容。
fn one(i: &ItemStack, mut extra: Option<Extra>) -> Result<Stack, CodecError> {
    let n = &*NAMES;
    // `item_of` 任何方块状态都认，物品的编号只有一个
    if reg().item_id(i.item) != Some(i.item) {
        return Err(bad(format!("没有编号是 {} 的物品", i.item)));
    }
    let count = u8::try_from(i.count).map_err(|_| bad(format!("一叠有 {} 个", i.count)))?;
    let mut s = Stack::new(i.item, count);
    let kind = kind(&s);
    let mut colors = None;
    for (k, (name, data)) in i.components.iter().enumerate() {
        if i.components[..k].iter().any(|c| c.0 == *name) {
            return Err(bad(format!("组件 {name} 写了两次")));
        }
        // 不登记没见过的名字：客户端可以一直发新的
        let r = &mut ByteReader::with(data, None, false);
        match *name {
            x if x == n.damage => s.damage = u16::try_from(r.read_var_int()?).map_err(|_| bad("磨损超出范围"))?,
            x if x == n.title => s.title = title_id(r.read_str(MAX_TEXT)?),
            x if x == n.patch => s.comps = components::try_load(r.read_str(MAX_TEXT)?).ok_or_else(|| bad("组件补丁读不懂"))?,
            x if x == n.firework && kind == TagKind::Firework => s.tag = firework_id(&read_firework(r)?),
            x if x == n.gun && kind == TagKind::Gun => s.tag = read_gun(r.read_str(MAX_TEXT)?, s.id)?,
            x if x == n.door_mat && kind == TagKind::Mat => {
                let image = r.read_byte_array_max(furniture::MAT_W * furniture::MAT_H)?;
                if image.len() != furniture::MAT_W * furniture::MAT_H || image.iter().any(|c| *c as usize >= furniture::MAT_COLORS.len()) {
                    return Err(bad("门垫的画不对"));
                }
                s.tag = furniture::mat_id(image);
            }
            x if x == n.tech && kind == TagKind::Tech => match data_from_text(r.read_str(MAX_TEXT)?) {
                0 => return Err(bad("科技物品的数据读不懂")),
                tag => s.tag = tag,
            },
            x if x == n.pack_colors && kind == TagKind::Backpack => colors = Some([r.read_int()? as u32, r.read_int()? as u32]),
            x if x == n.tag && matches!(kind, TagKind::Number | TagKind::Backpack) => {
                s.tag = r.read_var_int()? as u32;
                if kind == TagKind::Backpack && s.tag > PACK_MASK {
                    return Err(bad("背包的编号超出范围"));
                }
            }
            x if x == n.pack_look && kind == TagKind::Backpack => match &mut extra {
                Some((_, look)) => **look = Some(read_look(r)?),
                None => return Err(bad("里面的物品不该带着外观")),
            },
            x if x == n.inside => match &mut extra {
                Some((inside, _)) => **inside = read_inside(r)?,
                None => return Err(bad("里面的物品不该再带着内容")),
            },
            _ => return Err(bad(format!("{} 不该有组件 {name}", s.name()))),
        }
        if r.remaining() != 0 {
            return Err(bad(format!("组件 {name} 后面多出 {} 个字节", r.remaining())));
        }
    }
    if let Some(c) = colors {
        s.tag = backpack::with_colors(s.tag, c);
    }
    Ok(s)
}

/// 枪的写法是一层套一层的括号，读的时候也是一层层进去，先看套得深不深，免得把栈用完。
fn read_gun(text: &str, id: world::BlockId) -> Result<u32, CodecError> {
    let mut depth = 0usize;
    for c in text.bytes() {
        match c {
            b'{' => depth += 1,
            b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth > MAX_PARTS {
            return Err(bad("枪的配件套得太深"));
        }
    }
    // `gun::read` 给存档用，不认识的配件悄悄扔掉；一件一个括号，再写一次少了就是扔了东西
    let pieces = |s: &str| s.matches('{').count();
    let b = gun::read(text).filter(|b| b.id == id && pieces(&gun::write(b)) == pieces(text)).ok_or_else(|| bad("枪的样子读不懂"))?;
    Ok(gun::tag(&b))
}

fn read_firework(r: &mut ByteReader) -> Result<Firework, CodecError> {
    let flight = r.read_byte()?;
    let n = r.read_count_max(MAX_BURSTS)?;
    let mut bursts = Vec::with_capacity(n);
    let colors = |r: &mut ByteReader| -> Result<Vec<u32>, CodecError> { (0..r.read_count_max(MAX_BURSTS)?).map(|_| Ok(r.read_int()? as u32)).collect() };
    for _ in 0..n {
        let shape = r.read_byte()?;
        if shape > 4 {
            return Err(bad(format!("没有第 {shape} 种烟花")));
        }
        bursts.push(Burst { shape, colors: colors(r)?, fade: colors(r)?, trail: r.read_bool()?, twinkle: r.read_bool()? });
    }
    Ok(Firework { flight, bursts })
}

fn read_look(r: &mut ByteReader) -> Result<Look, CodecError> {
    let mut l = Look::default();
    for t in &mut l.tanks {
        if r.read_bool()? {
            let (fluid, full) = (r.read_byte()?, r.read_float()?);
            if !(0.0..=1.0).contains(&full) {
                return Err(bad("储罐的几成不对"));
            }
            *t = Some((fluid, full));
        }
    }
    l.forever = r.read_bool()?;
    let (s, turn, out) = (slot(r)?, r.read_byte()?, r.read_byte()? as i8);
    l.shown = s.map(|s| (s, turn, out));
    Ok(l)
}

fn read_inside(r: &mut ByteReader) -> Result<Vec<(u32, Vec<Slot>)>, CodecError> {
    let n = r.read_count_max(MAX_INSIDE)?;
    let mut out: Vec<(u32, Vec<Slot>)> = Vec::with_capacity(n);
    for _ in 0..n {
        let i = r.read_var_int()? as u32;
        if i == 0 || out.iter().any(|o| o.0 == i) {
            return Err(bad(format!("内容的编号 {i} 不对")));
        }
        let slots = (0..r.read_count_max(MAX_SLOTS)?).map(|_| slot(r)).collect::<Result<_, _>>()?;
        out.push((i, slots));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(n: &str) -> Stack {
        Stack::named(n, 1).unwrap_or_else(|| panic!("应有 {n}"))
    }

    fn samples() -> Vec<Stack> {
        let star = Burst { shape: 2, colors: vec![0xFF0000, 0x00FF00], fade: vec![0xFF], trail: true, twinkle: false };
        let mut rifle = named("ak47");
        gun::change(&mut rifle, |b| b.load(17));
        let mut image = vec![0; furniture::MAT_W * furniture::MAT_H];
        image[5] = 7;
        vec![
            Stack { count: 64, ..named("stone") },
            Stack { damage: 300, title: title_id("老伙计"), ..named("diamond_pickaxe") },
            Stack { comps: components::load("{\"minecraft:max_stack_size\":7}"), ..named("stick") },
            Stack { tag: firework_id(&Firework { flight: 3, bursts: vec![star; 2] }), ..named("firework_rocket") },
            rifle,
            Stack { tag: backpack::with_colors(9, [0x123456, 0x654321]), ..named("backpack") },
            Stack { tag: sim::tech::data_tag(&ItemData::Joules(1234)), ..named("energy_tablet") },
            Stack { tag: 41, ..named("filled_map") },
        ]
    }

    #[test]
    fn 每一种写了再读一样() {
        let lv = Level::new(1);
        for s in samples() {
            assert_eq!(read(&write(&s, &lv)).unwrap().stack, Some(s), "{}", s.name());
        }
        assert!(write(&samples()[0], &lv).components.is_empty(), "普通物品不带组件");
        assert_eq!(read(&ItemStack::EMPTY).unwrap(), Read::default());
    }

    #[test]
    fn 少一个字节就读不出来() {
        let lv = Level::new(1);
        for s in samples() {
            let good = write(&s, &lv);
            for k in 0..good.components.len() {
                let mut i = good.clone();
                let data = &i.components[k].1;
                i.components[k].1 = data.slice(..data.len() - 1);
                assert!(read(&i).is_err(), "{} 的 {}", s.name(), i.components[k].0);
            }
        }
    }

    #[test]
    fn 里面的里面也带着_每份一次() {
        let mut lv = Level::new(1);
        let small = lv.pack(vec![Some(named("diamond")), None]);
        let tool = Stack { tag: small, ..named("toolbox") };
        let big = lv.pack(vec![Some(tool), Some(tool)]);
        let s = Stack { tag: big, ..named("toolbox") };
        let r = read(&write(&s, &lv)).unwrap();
        assert_eq!((r.stack, r.inside), (Some(s), vec![(big, lv.packs[big as usize - 1].clone()), (small, lv.packs[small as usize - 1].clone())]));
    }
}
