//! 物品堆在网上的样子（openspec 变更 net-id-tables，design.md D1、D4；item-data-ownership，design.md D5）。两端都用这一份。
//!
//! 照原版 `ItemStack.STREAM_CODEC`：只写和默认不一样的，内容都放在组件里。装着的东西照 `ItemContainerContents`，
//! 一格格写在自己的组件里，里面的又装着东西也一样。读和写都不递归：对方发来的套多深都不会用光栈。

use game::stored::{TagKind, kind};
use protocol::game::types::{ITEM_STACK, ItemStack};
use protocol::{ByteReader, CodecError, FriendlyByteBuf, StreamCodec};
use sim::item::{Burst, Firework, MAX_CONTENTS, Name, Slot, Stack};
use sim::tech::{data_from_text, data_readable, data_text};
use sim::components;
use std::collections::HashMap;
use std::sync::LazyLock;
use world::Identifier;
use world::blocks::reg;

/// 盒子套盒子最多几层（`NbtAccounter.MAX_STACK_DEPTH`）。
pub const MAX_DEPTH: usize = 512;
/// 一件物品里装的东西最多写多少字节：整条消息最多 8 MiB，留一点给包里别的。
pub const MAX_INSIDE: usize = (8 << 20) - (64 << 10);
/// 给包头、编号和同一包里最多 4096 格的空物品留余量。
pub(crate) const MAX_ITEM: usize = (8 << 20) - (8 << 10);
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
    sim::hooks::server::set_network_stack_codec((|s| encode(&write(s)), |bytes| {
        if bytes.len() > MAX_ITEM {
            return None;
        }
        let mut r = ByteReader::new(bytes);
        let item = ITEM_STACK.decode(&mut r).ok()?;
        if r.remaining() != 0 {
            return None;
        }
        read(&item).ok()?
    }));
}


fn bad(why: impl Into<String>) -> CodecError {
    CodecError::new(why)
}

// ---------------------------------------------------------------- 写

/// ITEM_STACK 编码长度上界：每个变长整数按五字节，标识符按 UTF-8 字节数。
pub(crate) fn bound(i: &ItemStack) -> usize {
    i.wire_bound()
}

pub fn write(s: &Stack) -> ItemStack {
    let mut out = plain(s);
    if !s.contents().is_empty() {
        let budget = MAX_INSIDE.min(MAX_ITEM.saturating_sub(bound(&out) + 10 + NAMES.inside.as_str().len()));
        put(&mut out, NAMES.inside, |o| {
            o.write_bytes(&inside(s, budget)?);
            Ok(())
        });
    }
    out
}

/// 一份内容写出来的样子：里面还装着东西的物品，那一段空着，记在 `holes` 里。
struct Node {
    bytes: Vec<u8>,
    /// (在 `bytes` 的哪里, 放第几个 `Node`)
    holes: Vec<(usize, usize)>,
    /// 填满以后一共多长、几层。
    len: usize,
    depth: usize,
}

/// `s` 装着的东西写成字节。同一份内容在包里要展开，先从里往外算好每份多长（每份只算一次），太长、太深的不写：
/// 不先算的话，几份互相套着的内容能写到内存用完。
fn inside(s: &Stack, budget: usize) -> Result<Vec<u8>, CodecError> {
    let mut nodes: Vec<Node> = Vec::new();
    let mut left = budget;
    let mut done: HashMap<usize, usize> = HashMap::new();
    // 里面的先写：第一次看到时先把里面没写的排上，第二次看到时里面的都写好了
    let mut todo = vec![s];
    while let Some(&s) = todo.last() {
        if !done.contains_key(&s.contents_id()) {
            let more = todo.len();
            todo.extend(s.contents().iter().flatten().filter(|s| !s.contents().is_empty() && !done.contains_key(&s.contents_id())));
            if todo.len() > more {
                continue;
            }
            done.insert(s.contents_id(), nodes.len());
            // 每份暂存的字节在成品里至少出现一次。重复引用只在展开长度里多算。
            let part = node(s.contents(), |s| done[&s.contents_id()], &nodes, left, budget)?;
            left -= part.bytes.len();
            nodes.push(part);
        }
        todo.pop();
    }
    let top = nodes.last().ok_or_else(|| bad("里面是空的"))?;
    let mut out = Vec::with_capacity(top.len);
    // (第几份, 抄到哪里, 填到第几个洞)
    let mut at = vec![(nodes.len() - 1, 0, 0)];
    while let Some((k, from, hole)) = at.last_mut() {
        let n = &nodes[*k];
        let next = n.holes.get(*hole);
        let end = next.map_or(n.bytes.len(), |h| h.0);
        out.extend_from_slice(&n.bytes[*from..end]);
        (*from, *hole) = (end, *hole + 1);
        match next {
            Some(h) => at.push((h.1, 0, 0)),
            None => _ = at.pop(),
        }
    }
    Ok(out)
}

/// `of` = 里面的物品装着的是第几个写好的。
fn node(items: &[Slot], of: impl Fn(&Stack) -> usize, nodes: &[Node], left: usize, budget: usize) -> Result<Node, CodecError> {
    let mut o = FriendlyByteBuf::new();
    let (mut holes, mut len, mut depth) = (Vec::new(), 0usize, 0);
    o.write_count(items.len())?;
    let check = |bytes: usize, nested: usize| {
        if bytes > left || bytes.saturating_add(nested) > budget {
            Err(bad(format!("里面的东西超过 {budget} 字节")))
        } else {
            Ok(())
        }
    };
    for s in items {
        check(o.len(), len)?;
        let Some(s) = s else {
            ITEM_STACK.encode(&mut o, &ItemStack::EMPTY)?;
            continue;
        };
        let mut i = plain(s);
        if s.contents().is_empty() {
            ITEM_STACK.encode(&mut o, &i)?;
            continue;
        }
        // 放在最后写一个空的，再把最后那个字节（长度 0）换成真的长度
        i.components.push((NAMES.inside, Default::default()));
        ITEM_STACK.encode(&mut o, &i)?;
        let mut bytes = o.into_vec();
        bytes.pop();
        o = FriendlyByteBuf::with(bytes, None);
        let k = of(s);
        o.write_var_int(nodes[k].len as i32);
        holes.push((o.len(), k));
        len = len.saturating_add(nodes[k].len);
        depth = depth.max(nodes[k].depth);
    }
    check(o.len(), len)?;
    if depth >= MAX_DEPTH {
        return Err(bad(format!("里面的东西超过 {MAX_DEPTH} 层")));
    }
    len += o.len();
    Ok(Node { bytes: o.into_vec(), holes, len, depth: depth + 1 })
}

/// 写不下的组件不写，留一条警告；别的照发。
fn put(out: &mut ItemStack, name: Identifier, f: impl FnOnce(&mut FriendlyByteBuf) -> Result<(), CodecError>) {
    let mut o = FriendlyByteBuf::new();
    match f(&mut o) {
        Ok(()) => out.components.push((name, o.into_vec().into())),
        Err(e) => world::log::warn_once(format!("物品的 {name} 写不成包：{}", e.0)),
    }
}

/// 不带装着的东西。只给看个样子的（效果里的物品）用它，别的用 [`write`]。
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
    match kind(s) {
        TagKind::Firework if !s.firework_ref().is_plain() => put(out_, n.firework, |o| write_firework(o, s.firework())),
        TagKind::Tech if s.tech().is_some() => put(out_, n.tech, |o| o.write_utf_max(&data_text(s), MAX_TEXT)),
        TagKind::Number if s.tag != 0 => put(out_, n.tag, |o| number(o, s.tag)),
        _ => {}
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
pub fn read(i: &ItemStack) -> Result<Slot, CodecError> {
    decode(i, true)
}

/// 只看写得对不对，和 [`read`] 同样的检查，什么都不造。
pub fn check(i: &ItemStack) -> Result<(), CodecError> {
    decode(i, false).map(drop)
}

/// `keep` 是 false 时只检查：名字、补丁、烟花、科技数据、装着的东西都不造，读出来的 `Stack` 里没有这几样。
fn decode(i: &ItemStack, keep: bool) -> Result<Slot, CodecError> {
    if i.is_empty() {
        return Ok(None);
    }
    let (s, inside) = top(i, keep)?;
    Ok(Some(match inside {
        Some(data) => fill(s, data, keep)?,
        None => s,
    }))
}

/// 读 [`plain`] 写的一格，可以是空的；装着东西的不收。`keep` 同 [`decode`]。
pub(crate) fn slot(r: &mut ByteReader, keep: bool) -> Result<Slot, CodecError> {
    let i = ITEM_STACK.decode(r)?;
    if i.is_empty() {
        return Ok(None);
    }
    match top(&i, keep)? {
        (s, None) => Ok(Some(s)),
        (s, Some(_)) => Err(bad(format!("这里的 {} 不该装着东西", s.name()))),
    }
}

fn top(i: &ItemStack, keep: bool) -> Result<(Stack, Option<&[u8]>), CodecError> {
    one(i.item, i.count, i.components.iter().map(|(n, d)| Ok((*n, &d[..]))), keep)
}

/// 正在读的一层。
struct Layer<'a> {
    /// 这些格子是它的。
    owner: Stack,
    r: ByteReader<'a>,
    left: usize,
    slots: Vec<Slot>,
}

impl<'a> Layer<'a> {
    fn new(owner: Stack, data: &'a [u8]) -> Result<Self, CodecError> {
        // 不登记没见过的名字：客户端可以一直发新的
        let mut r = ByteReader::with(data, None, false);
        let left = r.read_count_max(MAX_CONTENTS)?;
        Ok(Layer { owner, r, left, slots: Vec::with_capacity(left) })
    }
}

/// 把 `data` 里一格格的东西装进 `s`。直接在收到的字节上往里读，读完一层装好再接着读外面那层。
fn fill(s: Stack, data: &[u8], keep: bool) -> Result<Stack, CodecError> {
    let mut layers = vec![Layer::new(s, data)?];
    loop {
        let depth = layers.len();
        let l = layers.last_mut().expect("最外面那层读完就返回了");
        if l.left > 0 {
            l.left -= 1;
            match next(&mut l.r, keep)? {
                None => l.slots.push(None),
                Some((s, None)) => l.slots.push(Some(s)),
                Some(_) if depth == MAX_DEPTH => return Err(bad(format!("盒子套盒子超过 {MAX_DEPTH} 层"))),
                Some((s, Some(data))) => layers.push(Layer::new(s, data)?),
            }
            continue;
        }
        let Layer { mut owner, r, slots, .. } = layers.pop().expect("刚看过");
        end(NAMES.inside, &r)?;
        if keep {
            owner.set_contents(slots);
        }
        match layers.last_mut() {
            Some(l) => l.slots.push(Some(owner)),
            None => return Ok(owner),
        }
    }
}

type Found<'a> = (Stack, Option<&'a [u8]>);

/// 读 [`ITEM_STACK`] 写的一格，组件的内容不抄出来。
fn next<'a>(r: &mut ByteReader<'a>, keep: bool) -> Result<Option<Found<'a>>, CodecError> {
    let Some((item, count, n)) = ITEM_STACK.decode_head(r)? else { return Ok(None) };
    one(item, count, (0..n).map(|_| ITEM_STACK.decode_component(r)), keep).map(Some)
}

fn end(name: Identifier, r: &ByteReader) -> Result<(), CodecError> {
    if r.remaining() == 0 { Ok(()) } else { Err(bad(format!("组件 {name} 后面多出 {} 个字节", r.remaining()))) }
}

/// 读一件物品，装着的东西先不读，把它的字节交出来。
fn one<'a>(item: u32, count: i32, components: impl Iterator<Item = Result<(Identifier, &'a [u8]), CodecError>>, keep: bool) -> Result<Found<'a>, CodecError> {
    let n = &*NAMES;
    // `item_of` 任何方块状态都认，物品的编号只有一个
    if reg().item_id(item) != Some(item) {
        return Err(bad(format!("没有编号是 {item} 的物品")));
    }
    let count = u8::try_from(count).map_err(|_| bad(format!("一叠有 {count} 个")))?;
    let mut s = Stack::new(item, count);
    let mut inside = None;
    let kind = kind(&s);
    let mut seen: Vec<Identifier> = Vec::new();
    for c in components {
        let (name, data) = c?;
        if seen.contains(&name) {
            return Err(bad(format!("组件 {name} 写了两次")));
        }
        seen.push(name);
        // 不登记没见过的名字：客户端可以一直发新的
        let r = &mut ByteReader::with(data, None, false);
        match name {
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
            x if x == n.inside => {
                inside = Some(data);
                continue;
            }
            _ => return Err(bad(format!("{} 不该有组件 {name}", s.name()))),
        }
        end(name, r)?;
    }
    Ok((s, inside))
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


#[cfg(test)]
mod tests {
    use sim::tech::ItemData;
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
        for s in samples() {
            assert_eq!(read(&write(&s)).unwrap(), Some(s.clone()), "{}", s.name());
        }
        assert!(write(&samples()[0]).components.is_empty(), "普通物品不带组件");
        assert_eq!(read(&ItemStack::EMPTY).unwrap(), None);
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
            let got = read(&i).unwrap();
            assert!(seen(), "{name}：读了应当登记");
            drop(got);
            assert!(!seen(), "{name}：没人用了应当释放");
        }
    }

    /// 只检查时名字、补丁、烟花、科技数据、装着的东西都没有，别的照样读。
    #[test]
    fn 只检查的读出来是_0() {
        let full = named("shulker_box").with_contents(vec![None, Some(named("toolbox").with_contents(vec![Some(named("diamond"))]))]);
        for s in samples().into_iter().chain([full]) {
            let got = decode(&write(&s), false).unwrap().unwrap();
            assert_eq!(got, Stack { data: Default::default(), ..s.clone() }, "{}", s.name());
        }
    }

    #[test]
    fn 少一个字节就读不出来() {
        for s in samples() {
            let good = write(&s);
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
    fn 里面的里面也带着() {
        let tool = named("toolbox").with_contents(vec![Some(named("diamond")), None]);
        let s = named("toolbox").with_contents(vec![Some(tool.clone()), None, Some(tool.clone())]);
        let got = read(&write(&s)).unwrap().unwrap();
        assert_eq!(got.contents(), [Some(tool.clone()), None, Some(tool)]);
        assert_eq!(got, s);
    }

    /// 一层里放两个一样的，套 40 层：内存里 40 份，展开是 2 的 40 次方份。写之前就该知道写不下。
    #[test]
    fn 展开太大的不写里面的() {
        let mut s = named("diamond");
        for _ in 0..40 {
            s = named("crate").with_contents(vec![Some(s.clone()), Some(s)]);
        }
        let start = std::time::Instant::now();
        let i = write(&s);
        assert!(start.elapsed().as_secs() < 5, "用了 {:?}", start.elapsed());
        assert_eq!(i, plain(&s), "只写是什么、几个");
        assert_eq!(read(&i).unwrap(), Some(named("crate")));
    }

    #[test]
    fn 单份临时字节和展开长度各有限额() {
        let s = named("stick").with_title(Name::new(&"名".repeat(1024)));
        let leaf = named("crate").with_contents(vec![Some(s)]);
        let n = inside(&leaf, MAX_INSIDE).unwrap().len();
        assert!(node(leaf.contents(), |_| unreachable!(), &[], n - 1, MAX_INSIDE).is_err());
        let pair = named("crate").with_contents(vec![Some(leaf.clone()), Some(leaf)]);
        let full = inside(&pair, MAX_INSIDE).unwrap();
        assert!(full.len() > 2 * n);
        assert_eq!(inside(&pair, full.len()).unwrap(), full);
        assert!(inside(&pair, full.len() - 1).is_err());
    }

    /// 写得下和写不下的分界，写出来的一定读得回来。
    #[test]
    fn 层数的上限写和读一样() {
        let nest = |n: usize| (0..n).fold(named("diamond"), |s, _| named("crate").with_contents(vec![Some(s)]));
        let s = nest(MAX_DEPTH);
        assert_eq!(read(&write(&s)).unwrap(), Some(s));
        let s = nest(MAX_DEPTH + 1);
        assert_eq!(write(&s), plain(&s), "多一层就不写里面的");
    }
}
