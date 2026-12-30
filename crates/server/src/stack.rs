//! 物品堆在网上的样子（openspec 变更 net-id-tables，design.md D1、D2、D4）。两端都用这一份。
//!
//! `Stack` 的 `title`、`comps`、`tag` 大多是本进程表里的编号，另一个进程的同一个编号是别的东西，所以这里写内容，
//! 收到以后登记进自己的表、换成自己的编号。照原版 `ItemStack.STREAM_CODEC`：只写和默认不一样的，内容都放在组件里。

use game::stored::{TagKind, kind};
use protocol::game::types::{ITEM_STACK, ItemStack};
use protocol::{ByteReader, CodecError, FriendlyByteBuf, StreamCodec};
use sim::item::{Burst, Firework, Name, Slot, Stack};
use sim::level::Level;
use sim::tech::{ItemData, data_from_text, data_readable, data_text};
use sim::components;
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

struct Names {
    damage: Identifier,
    title: Identifier,
    patch: Identifier,
    firework: Identifier,
    tech: Identifier,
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
        tech: of("tech"),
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
}

fn bad(why: impl Into<String>) -> CodecError {
    CodecError::new(why)
}

// ---------------------------------------------------------------- 写

/// 判断要不要重发时，比上次写出来的，不比 `Stack`：里面的东西变了，`Stack` 不变。
pub fn write(s: &Stack, lv: &Level) -> ItemStack {
    let n = &*NAMES;
    let mut out = plain(s);
    let inside = inside(s, lv);
    if !inside.is_empty() {
        put(&mut out, n.inside, |o| {
            o.write_count(inside.len())?;
            for &i in &inside {
                let items = &lv.packs[i as usize - 1];
                o.write_var_int(i as i32);
                o.write_count(items.len())?;
                for s in items {
                    ITEM_STACK.encode(o, &s.clone().map_or(ItemStack::EMPTY, |s| plain(&s)))?;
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
        TagKind::Number if s.name() != "filled_map" => s.tag,
        TagKind::Tech => match s.tech() {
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
        Err(e) => world::log::warn_once(format!("物品的 {name} 写不成包：{}", e.0)),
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
    if !s.title().is_empty() {
        put(out_, n.title, |o| o.write_utf_max(s.title().as_str(), MAX_TEXT));
    }
    if !s.comps().is_empty() {
        put(out_, n.patch, |o| o.write_utf_max(&components::save(s.comps()), MAX_TEXT));
    }
    if s.tag == 0 {
        return out;
    }
    match kind(s) {
        TagKind::Firework => put(out_, n.firework, |o| write_firework(o, s.firework())),
        TagKind::Tech => put(out_, n.tech, |o| o.write_utf_max(&data_text(s), MAX_TEXT)),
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
    slot(r, true)?.ok_or_else(|| bad("该有物品的地方是空的"))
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

// ---------------------------------------------------------------- 读

/// 对方发来的，什么都可能有：不对的都是错误，不猜。
pub fn read(i: &ItemStack) -> Result<Read, CodecError> {
    decode(i, true)
}

/// 只看写得对不对，和 [`read`] 同样的检查，什么都不登记：登记了的不释放，不收的物品不能占内存。
pub fn check(i: &ItemStack) -> Result<(), CodecError> {
    decode(i, false).map(drop)
}

/// `keep` 是 false 时只检查：名字、补丁、烟花、科技数据不登记，读出来的 `Stack` 里没有这几样。
fn decode(i: &ItemStack, keep: bool) -> Result<Read, CodecError> {
    let mut out = Read::default();
    if !i.is_empty() {
        out.stack = Some(one(i, Some(&mut out.inside), keep)?);
    }
    Ok(out)
}

/// 读 [`plain`] 写的一格，可以是空的；带着内容的不收。`keep` 同 [`decode`]。
pub(crate) fn slot(r: &mut ByteReader, keep: bool) -> Result<Slot, CodecError> {
    let i = ITEM_STACK.decode(r)?;
    if i.is_empty() { Ok(None) } else { one(&i, None, keep).map(Some) }
}

type Extra<'a> = &'a mut Vec<(u32, Vec<Slot>)>;

/// `extra` 是 `None` 时是别的物品里面的，不许再带内容。
fn one(i: &ItemStack, mut extra: Option<Extra>, keep: bool) -> Result<Stack, CodecError> {
    let n = &*NAMES;
    // `item_of` 任何方块状态都认，物品的编号只有一个
    if reg().item_id(i.item) != Some(i.item) {
        return Err(bad(format!("没有编号是 {} 的物品", i.item)));
    }
    let count = u8::try_from(i.count).map_err(|_| bad(format!("一叠有 {} 个", i.count)))?;
    let mut s = Stack::new(i.item, count);
    let kind = kind(&s);
    for (k, (name, data)) in i.components.iter().enumerate() {
        if i.components[..k].iter().any(|c| c.0 == *name) {
            return Err(bad(format!("组件 {name} 写了两次")));
        }
        // 不登记没见过的名字：客户端可以一直发新的
        let r = &mut ByteReader::with(data, None, false);
        match *name {
            x if x == n.damage => s.damage = u16::try_from(r.read_var_int()?).map_err(|_| bad("磨损超出范围"))?,
            x if x == n.title => {
                let text = r.read_str(MAX_TEXT)?;
                if keep {
                    s.set_title(Name::new(text));
                }
            }
            x if x == n.patch => {
                let text = r.read_str(MAX_TEXT)?;
                let patch = if keep { components::try_load(text, MAX_TEXT) } else { components::readable(text, MAX_TEXT).then(Default::default) };
                s.set_comps(patch.ok_or_else(|| bad("组件补丁读不懂，或者太长"))?);
            }
            x if x == n.firework && kind == TagKind::Firework => {
                let f = read_firework(r)?;
                if keep {
                    s = s.with_firework(&f);
                }
            }
            x if x == n.tech && kind == TagKind::Tech => {
                let text = r.read_str(MAX_TEXT)?;
                let unread = || bad("科技物品的数据读不懂");
                if keep {
                    s = s.with_tech(data_from_text(text).ok_or_else(unread)?);
                } else if !data_readable(text) {
                    return Err(unread());
                }
            }
            x if x == n.tag && kind == TagKind::Number => s.tag = r.read_var_int()? as u32,
            x if x == n.inside => match &mut extra {
                Some(inside) => **inside = read_inside(r, keep)?,
                None => return Err(bad("里面的物品不该再带着内容")),
            },
            _ => return Err(bad(format!("{} 不该有组件 {name}", s.name()))),
        }
        if r.remaining() != 0 {
            return Err(bad(format!("组件 {name} 后面多出 {} 个字节", r.remaining())));
        }
    }
    Ok(s)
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

fn read_inside(r: &mut ByteReader, keep: bool) -> Result<Vec<(u32, Vec<Slot>)>, CodecError> {
    let n = r.read_count_max(MAX_INSIDE)?;
    let mut out: Vec<(u32, Vec<Slot>)> = Vec::with_capacity(n);
    for _ in 0..n {
        let i = r.read_var_int()? as u32;
        if i == 0 || out.iter().any(|o| o.0 == i) {
            return Err(bad(format!("内容的编号 {i} 不对")));
        }
        let slots = (0..r.read_count_max(MAX_SLOTS)?).map(|_| slot(r, keep)).collect::<Result<_, _>>()?;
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
        vec![
            Stack { count: 64, ..named("stone") },
            Stack { damage: 300, ..named("diamond_pickaxe") }.with_title(Name::new("老伙计")),
            named("stick").with_comps(components::load("{\"minecraft:max_stack_size\":7}")),
            named("firework_rocket").with_firework(&Firework { flight: 3, bursts: vec![star; 2] }),
            named("energy_tablet").with_tech(ItemData::Joules(1234)),
            Stack { tag: 41, ..named("filled_map") },
        ]
    }

    #[test]
    fn 每一种写了再读一样() {
        let lv = Level::new(1);
        for s in samples() {
            assert_eq!(read(&write(&s, &lv)).unwrap().stack, Some(s.clone()), "{}", s.name());
        }
        assert!(write(&samples()[0], &lv).components.is_empty(), "普通物品不带组件");
        assert_eq!(read(&ItemStack::EMPTY).unwrap(), Read::default());
    }

    /// 从没见过的名字、补丁、烟花、科技数据，检查以后还是没登记；读了才登记（说明查得出来）。
    #[test]
    fn 没见过的只检查不登记() {
        let text = |s: &str| {
            let mut o = FriendlyByteBuf::new();
            o.write_utf(s).unwrap();
            o
        };
        let rocket = Firework { flight: 77, bursts: Vec::new() };
        let mut bytes = FriendlyByteBuf::new();
        write_firework(&mut bytes, &rocket).unwrap();
        let (patch, joules) = ("{\"minecraft:custom_data\":{rmc_check_only:1}}", ItemData::Joules(987_654_321_123));
        let n = &*NAMES;
        type Seen<'a> = &'a dyn Fn() -> bool;
        let cases: [(&str, Identifier, FriendlyByteBuf, Seen); 4] = [
            ("stone", n.title, text("只检查的名字"), &|| sim::item::is_title_registered("只检查的名字")),
            ("stone", n.patch, text(patch), &|| components::is_registered(patch)),
            ("firework_rocket", n.firework, bytes, &|| sim::item::is_firework_registered(&rocket)),
            ("energy_tablet", n.tech, text("{\"Joules\":987654321123}"), &|| sim::tech::is_data_registered(&joules)),
        ];
        for (item, name, data, seen) in cases {
            let i = ItemStack { components: vec![(name, data.into_vec().into())], ..ItemStack::new(named(item).id, 1) };
            check(&i).unwrap();
            assert!(!seen(), "{name}：只检查的登记了");
            read(&i).unwrap();
            assert!(seen(), "{name}：读了应当登记");
        }
    }

    /// 只检查时名字、补丁、烟花、科技数据都没有，别的照样读。
    #[test]
    fn 只检查的读出来是_0() {
        let lv = Level::new(1);
        for s in samples() {
            let got = decode(&write(&s, &lv), false).unwrap().stack.unwrap();
            let tag = if kind(&s) == TagKind::Number { s.tag } else { 0 };
            assert_eq!(got, Stack { tag, ..s.clone() }.with_title(Default::default()).with_comps(Default::default()), "{}", s.name());
        }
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

    // 物品包在查权限之前就读，谁都发得出来
    #[test]
    fn 附魔的名字太长只是读不出来() {
        let of = |id: &str| {
            let mut i = ItemStack::new(reg().item_id(named("iron_sword").id).unwrap(), 1);
            put(&mut i, NAMES.patch, |o| o.write_utf_max(&format!(r#"{{"minecraft:enchantments":{{"{id}":1}}}}"#), MAX_TEXT));
            assert_eq!(i.components.len(), 1, "前提：写进去了");
            read(&i)
        };
        assert!(of("minecraft:sharpness").is_ok());
        assert!(of(&format!("{}:x", "a".repeat(70_000))).is_err());
    }

    #[test]
    fn 里面的里面也带着_每份一次() {
        let mut lv = Level::new(1);
        let small = lv.pack(vec![Some(named("diamond")), None]);
        let tool = Stack { tag: small, ..named("toolbox") };
        let big = lv.pack(vec![Some(tool.clone()), Some(tool)]);
        let s = Stack { tag: big, ..named("toolbox") };
        let r = read(&write(&s, &lv)).unwrap();
        assert_eq!((r.stack, r.inside), (Some(s), vec![(big, lv.packs[big as usize - 1].clone()), (small, lv.packs[small as usize - 1].clone())]));
    }
}
