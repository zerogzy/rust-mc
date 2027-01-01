//! 一把枪（或一个配件）现在的样子：装了什么、剩几发、选了哪种射击模式、用哪个瞄具。
//! 写成一行字（[`write`]）存在物品的 `minecraft:custom_data` 组件里；刚做出来的样子不写。每种只记最近读过的配置，不用每帧拆字。

use modapi::components::{Patch, Tag, apply, patch};
use modapi::{BlockId, Stack};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, PoisonError, RwLock};

use super::data::{Cond, Ctx, Def, Feats, Gun, Mode, Part, Pip, Shell, Shot, When, def, gun_of, named};

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Build {
    pub id: BlockId,
    pub parts: Vec<Build>,
    /// (弹药名，空 = 枪自己的弹药, 几发)，按名字排，不记 0 发的。
    pub ammo: Vec<(String, u32)>,
    pub mode: String,
    /// 选中的瞄具路径（"/" = 枪自己）。
    pub scope: String,
}

/// 两张表都只按物品种类增长，不留下物品的组件补丁。
static FRESH: LazyLock<RwLock<HashMap<BlockId, Arc<Build>>>> = LazyLock::new(Default::default);
static SEEN: LazyLock<RwLock<HashMap<BlockId, (String, Arc<Build>)>>> = LazyLock::new(Default::default);

const DATA: &str = "minecraft:custom_data";
/// 自己在 `custom_data` 里的那一项。
const KEY: &str = "pointblank_build";
/// 配件最多套几层：再深的是坏数据。
const DEPTH: usize = 16;

/// 刚做出来的样子：没子弹、带着出厂配件。
pub fn fresh(id: BlockId) -> Arc<Build> {
    if let Some(b) = FRESH.read().unwrap_or_else(PoisonError::into_inner).get(&id) {
        return b.clone();
    }
    // 做的时候会再进来（出厂配件），不能拿着锁
    let mut b = Build { id, ..Build::default() };
    if let Some(d) = def(id) {
        let list = d.gun.as_ref().map(|g| &g.defaults).or(d.part.as_ref().map(|p| &p.defaults));
        b.parts = list.into_iter().flatten().filter_map(|n| named(n)).map(|p| (*fresh(p.id)).clone()).collect();
        b.settle();
    }
    FRESH.write().unwrap_or_else(PoisonError::into_inner).entry(id).or_insert_with(|| Arc::new(b)).clone()
}

/// 物品格子里那件东西的样子；没写、写坏了的当刚做出来的。
pub fn build(s: &Stack) -> Arc<Build> {
    let data = patch(s.comps()).get(DATA).and_then(|t| t.as_ref()?.as_compound()?.get(KEY));
    let Some(Tag::String(t)) = data else { return fresh(s.id) };
    if let Some((last, b)) = SEEN.read().unwrap_or_else(PoisonError::into_inner).get(&s.id)
        && last == t
    {
        return b.clone();
    }
    let Some(b) = read(t).filter(|b| b.id == s.id) else { return fresh(s.id) };
    let b = Arc::new(b);
    SEEN.write().unwrap_or_else(PoisonError::into_inner).insert(s.id, (t.clone(), b.clone()));
    b
}

/// 把样子写到这件东西上；`custom_data` 里别人的不动。
pub fn put(s: &mut Stack, b: &Build) {
    let mut data = patch(s.comps()).get(DATA).and_then(|t| t.as_ref()?.as_compound()).cloned().unwrap_or_default();
    if *fresh(b.id) == *b {
        data.remove(KEY);
    } else {
        data.insert(KEY.into(), Tag::String(write(b)));
    }
    let more: Patch = [(DATA.to_string(), (!data.is_empty()).then_some(Tag::Compound(data)))].into();
    apply(s, &more);
}

/// 改一改格子里那把枪。
pub fn change(s: &mut Stack, f: impl FnOnce(&mut Build)) {
    let mut b = (*build(s)).clone();
    f(&mut b);
    b.settle();
    put(s, &b);
}

/// 写成一行字：名字{配件,…|弹药:几发,…|模式|瞄具}。
pub fn write(b: &Build) -> String {
    let parts: Vec<String> = b.parts.iter().map(write).collect();
    let ammo: Vec<String> = b.ammo.iter().map(|(n, c)| format!("{n}:{c}")).collect();
    format!("{}{{{}|{}|{}|{}}}", b.name(), parts.join(","), ammo.join(","), b.mode, b.scope)
}

/// 读回来；不认识的东西扔掉。
pub fn read(s: &str) -> Option<Build> {
    fn one(s: &str, depth: usize) -> Option<(Option<Build>, &str)> {
        if depth > DEPTH {
            return None;
        }
        let i = s.find('{')?;
        let name = &s[..i];
        let mut rest = &s[i + 1..];
        let mut b = Build::default();
        while !rest.starts_with('|') {
            let (p, r) = one(rest, depth + 1)?;
            b.parts.extend(p);
            rest = r.strip_prefix(',').unwrap_or(r);
        }
        let end = rest.find('}')?;
        let mut f = rest[1..end].split('|');
        for a in f.next()?.split(',').filter(|a| !a.is_empty()) {
            let (n, c) = a.split_once(':')?;
            b.ammo.push((n.to_string(), c.parse().ok()?));
        }
        b.mode = f.next()?.to_string();
        b.scope = f.next()?.to_string();
        let known = named(name).map(|d| Build { id: d.id, ..b });
        Some((known, &rest[end + 1..]))
    }
    let mut b = one(s, 0)?.0?;
    b.settle();
    Some(b)
}

impl Build {
    pub fn def(&self) -> &'static Def {
        def(self.id).expect("不是枪械的物品")
    }
    pub fn name(&self) -> &'static str {
        def(self.id).map_or("", |d| d.name.as_str())
    }
    pub fn part(&self) -> Option<&'static Part> {
        def(self.id)?.part.as_ref()
    }
    pub fn gun(&self) -> &'static Gun {
        gun_of(self.id).expect("不是枪")
    }

    fn slots(&self) -> Option<(&'static [String], &'static [String])> {
        let d = def(self.id)?;
        match (&d.gun, &d.part) {
            (Some(g), _) => Some((&g.fits, &g.fit_groups)),
            (_, Some(p)) => Some((&p.fits, &p.fit_groups)),
            _ => None,
        }
    }

    /// 能不能往上装东西。
    pub fn hosts(&self) -> bool {
        self.slots().is_some_and(|(a, b)| !a.is_empty() || !b.is_empty())
    }

    /// 装得上吗。
    pub fn fits(&self, p: &Def) -> bool {
        let (Some((names, groups)), Some(part)) = (self.slots(), &p.part) else { return false };
        names.contains(&p.name) || part.groups.iter().any(|g| groups.contains(g))
    }

    /// 身上所有配件（连配件上的配件），按路径排："//瞄具/小瞄具"。
    pub fn walk(&self) -> Vec<(String, &Build)> {
        fn go<'a>(b: &'a Build, at: &str, out: &mut Vec<(String, &'a Build)>) {
            for p in &b.parts {
                let path = format!("{at}/{}", p.name());
                go(p, &path, out);
                out.push((path, p));
            }
        }
        let mut v = Vec::new();
        go(self, "/", &mut v);
        v.sort_by(|a, b| a.0.cmp(&b.0));
        v
    }

    /// 路径上的那件东西；"/" 是自己。
    pub fn at_mut(&mut self, path: &str) -> Option<&mut Build> {
        let mut b = self;
        for n in path.split('/').filter(|n| !n.is_empty()) {
            b = b.parts.iter_mut().find(|p| p.name() == n)?;
        }
        Some(b)
    }

    /// 带着某种本事、而且条件满足的。配件在前，枪自己在最后（Features.getEnabledFeatures）。
    pub fn enabled<T>(&self, get: impl Fn(&'static Feats) -> Option<&'static (Cond, T)>) -> Vec<(String, &'static T)> {
        let mut all = self.walk();
        all.push(("/".into(), self));
        all.into_iter()
            .filter_map(|(path, b)| {
                let (c, f) = get(&b.def().feats)?;
                c.test(&Ctx { item: b, ..Ctx::of(self) }).then_some((path, f))
            })
            .collect()
    }

    pub fn modes(&self) -> Vec<&'static Mode> {
        let walk = self.walk();
        self.def().feats.modes.iter().chain(walk.iter().flat_map(|(_, b)| &b.def().feats.modes)).collect()
    }

    pub fn mode(&self) -> Option<&'static Mode> {
        let own = &def(self.id)?.feats.modes;
        let same = |m: &&Mode| m.name == self.mode;
        // 十有八九是枪自己的，先不去翻配件。
        own.iter().find(same).or_else(|| self.modes().into_iter().find(same)).or(own.first())
    }

    /// 换到下一种射击模式；只有一种时返回 false。
    pub fn next_mode(&mut self) -> bool {
        let all = self.modes();
        let i = all.iter().position(|m| m.name == self.mode).map_or(0, |i| i + 1) % all.len().max(1);
        let name = all.get(i).map_or("", |m| m.name.as_str());
        let changed = name != self.mode;
        self.mode = name.to_string();
        changed
    }

    /// 用的是哪种弹药：枪自己的写 ""。
    pub fn pool(&self) -> &'static str {
        self.mode().and_then(|m| m.ammo.as_deref()).unwrap_or("")
    }

    pub fn endless(&self) -> bool {
        self.capacity() == u32::MAX
    }

    /// 现在这种模式里有几发。
    pub fn loaded(&self) -> u32 {
        if gun_of(self.id).is_none() {
            return 0;
        }
        if self.endless() {
            return i32::MAX as u32;
        }
        let pool = self.pool();
        self.ammo.iter().find(|a| a.0 == pool).map_or(0, |a| a.1)
    }

    pub fn load(&mut self, n: u32) {
        if self.endless() {
            return;
        }
        let pool = self.pool();
        self.ammo.retain(|a| a.0 != pool);
        if n > 0 {
            self.ammo.push((pool.to_string(), n));
            self.ammo.sort();
        }
    }

    pub fn capacity(&self) -> u32 {
        match self.mode() {
            Some(m) if m.ammo.is_some() => m.capacity,
            _ => self.gun().capacity,
        }
    }

    /// 能用的弹药名，按先后。
    pub fn rounds(&self) -> Vec<&'static str> {
        match self.mode().and_then(|m| m.ammo.as_deref()) {
            Some(a) => vec![a],
            None => self.gun().ammo.iter().map(String::as_str).collect(),
        }
    }

    /// 打出去的是弹丸（榴弹、火箭）的话，是哪种。
    pub fn shot(&self) -> Option<(&'static str, &'static Shot)> {
        self.rounds().into_iter().find_map(|n| named(n)?.shot.as_ref().map(|s| (n, s)))
    }

    pub fn can_aim(&self) -> bool {
        def(self.id).and_then(|d| d.feats.aiming.as_ref()).is_some_and(|a| a.0.test(&Ctx::of(self)))
    }

    /// 换到下一个瞄具（Attachments.selectNextAttachment）。
    pub fn next_scope(&mut self) {
        let pick = {
            let mut all = self.walk();
            all.retain(|(_, b)| b.part().is_some_and(|p| p.category == "scope") && b.can_aim());
            let after = all.iter().find(|(k, _)| !self.scope.is_empty() && *k > self.scope);
            match (after, all.first()) {
                (Some(x), _) => x.0.clone(),
                _ if self.can_aim() => "/".into(),
                (_, Some(x)) => x.0.clone(),
                _ => String::new(),
            }
        };
        self.scope = pick;
    }

    /// 选中的瞄具；没选就是枪自己。
    pub fn sight(&self) -> &Build {
        let mut b = self;
        for n in self.scope.split('/').filter(|n| !n.is_empty()) {
            match b.parts.iter().find(|p| p.name() == n) {
                Some(p) => b = p,
                None => return self,
            }
        }
        b
    }

    /// 装、拆之后把选中的瞄具、射击模式理顺。
    pub fn settle(&mut self) {
        if gun_of(self.id).is_none() {
            return;
        }
        let ok = match self.scope.as_str() {
            "" => false,
            "/" => self.can_aim(),
            s => self.walk().iter().any(|(k, b)| k == s && b.can_aim()),
        };
        if !ok {
            self.next_scope();
        }
        let all = self.modes();
        if !all.iter().any(|m| m.name == self.mode) {
            self.mode = all.first().map_or(String::new(), |m| m.name.clone());
        }
    }

    /// 瞄准时世界拉近多少。
    pub fn zoom(&self) -> f32 {
        self.sight().def().feats.aiming.as_ref().map_or(0.0, |a| a.1.0)
    }
    /// 带倍率的镜子：整个世界拉近多少。
    pub fn far_zoom(&self) -> f32 {
        self.pip().map_or(self.zoom(), |p| p.zoom)
    }
    pub fn pip(&self) -> Option<&'static Pip> {
        self.sight().def().feats.pip.as_ref()
    }

    pub fn recoil(&self) -> f64 {
        self.enabled(|f| f.recoil.as_ref()).iter().map(|x| *x.1).product::<f64>().clamp(0.01, 10.0)
    }
    pub fn accuracy(&self) -> f64 {
        self.enabled(|f| f.accuracy.as_ref()).iter().map(|x| *x.1).product::<f64>().clamp(0.1, 10.0)
    }

    /// 开枪的声音和音量。
    pub fn fire_sound(&self) -> Option<(&'static str, f32)> {
        let c = Ctx::of(self);
        for (_, list) in self.enabled(|f| f.sound.as_ref()) {
            if let Some(s) = list.iter().find(|s| s.2.test(&c)) {
                return Some((&s.0, s.1));
            }
        }
        let g = self.gun();
        g.fire_sound.as_deref().map(|s| (s, g.fire_volume))
    }

    /// 这一刻要放的特效：枪自己的，再是各配件的（EffectLauncher，不去重）。
    pub fn effects(&self, when: When) -> Vec<&'static str> {
        let c = Ctx::of(self);
        let parts = self.enabled(|f| f.flash.as_ref());
        let all = self.gun().effects.iter().chain(parts.into_iter().flat_map(|p| p.1));
        all.filter(|e| e.0 == when && e.2.test(&c)).map(|e| e.1.as_str()).collect()
    }

    pub fn shell(&self) -> Option<&'static Shell> {
        self.enabled(|f| f.shell.as_ref()).first().map(|x| x.1)
    }

    /// 皮肤换掉的贴图。
    pub fn skin(&self) -> Option<&'static str> {
        self.parts.iter().find_map(|b| b.def().feats.skin.as_deref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(b: &Build) -> Stack {
        let mut s = Stack::new(b.id, 1);
        super::put(&mut s, b);
        s
    }

    fn fit(b: &mut Build, n: &str) {
        let d = named(n).unwrap();
        assert!(b.fits(d), "{} 装不上 {n}", b.name());
        b.parts.push((*fresh(d.id)).clone());
        b.settle();
    }

    #[test]
    fn 读过枪不留补丁() {
        crate::testkit::install();
        let id = named("m16a1").unwrap().id;
        let mut s = Stack::new(id, 1);
        let marker = Tag::Compound([("rmc_test_release".into(), Tag::Int(173))].into());
        apply(&mut s, &Patch::from([(DATA.into(), Some(marker))]));
        change(&mut s, |b| b.load(3));
        let key = sim::components::save(s.comps());
        let b = build(&s);
        assert_eq!(b.loaded(), 3);
        assert!(sim::components::is_registered(&key));
        drop(s);
        assert!(!sim::components::is_registered(&key), "读过枪不该让补丁一直活着");
        assert_eq!(b.loaded(), 3);
    }

    #[test]
    fn builds() {
        crate::testkit::install();
        // 每把枪都能造出来、都有射击模式和弹药。
        for d in super::super::data::data().defs.iter().filter(|d| d.gun.is_some()) {
            let b = fresh(d.id);
            assert!(b.mode().is_some() && !b.rounds().is_empty(), "{}", d.name);
            assert!(stack(&b).comps().is_empty());
        }
        let mut b = (*fresh(named("m16a1").unwrap().id)).clone();
        assert_eq!(b.scope, "/");
        fit(&mut b, "m16a3kit");
        let kit = b.at_mut("//m16a3kit").unwrap();
        fit(kit, "acog");
        fit(kit, "m203launcher");
        b.settle();
        b.next_scope();
        assert_eq!(b.scope, "//m16a3kit/acog");
        assert!(b.pip().is_some());
        // 装了套件就没有机械瞄具了
        b.next_scope();
        assert_eq!(b.scope, "//m16a3kit/acog");
        while b.mode != "grenade_launcher" {
            assert!(b.next_mode());
        }
        assert_eq!((b.capacity(), b.rounds()), (1, vec!["grenade40mm"]));
        b.load(1);
        let s = stack(&b);
        assert!(!s.comps().is_empty() && stack(&b).comps() == s.comps());
        assert_eq!(*build(&s), b);
        assert_eq!(read(&write(&b)), Some(b.clone()));
        assert_eq!(b.fire_sound(), Some(("mgl_shoot", 6.0)));
        assert_eq!(b.effects(When::Firing), vec!["launcher_muzzle"]);
    }

    /// 套得太深、断了一半的都是坏数据，当刚做出来的；别的模组写在 `custom_data` 里的不动。
    #[test]
    fn bad_data() {
        crate::testkit::install();
        let deep = "m16a1{".repeat(100_000);
        for bad in [deep.as_str(), "", "m16a1", "m16a1{", "m16a1{|||", "m16a1{||x}", "m16a1{|ammo:-1||}"] {
            assert_eq!(read(bad), None, "{}", &bad[..bad.len().min(30)]);
        }
        let id = named("m16a1").unwrap().id;
        let mut s = Stack::new(id, 1);
        let data = |k: &str, v: &str| -> Patch { [(DATA.to_string(), Some(Tag::Compound([(k.to_string(), Tag::String(v.into()))].into())))].into() };
        apply(&mut s, &data(KEY, &deep));
        assert_eq!(build(&s), fresh(id));
        apply(&mut s, &data("someone", "else"));
        let old = s.comps().clone();
        change(&mut s, |b| b.load(3));
        assert_eq!(build(&s).loaded(), 3);
        change(&mut s, |b| b.load(0));
        assert_eq!(*s.comps(), old);
    }
}
