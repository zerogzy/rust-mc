//! 动物：戴着猪、牛、羊、鸡的头套，它们就跟着走；牛有时生双胞胎。

use modapi::{Act, AnimalExt, Herd, Kind, Mob, Moment, Registrar, Watcher, mob_flag as flag};

/// ClothingTemptGoal：动物认哪件穿在身上的。
fn hood(k: Kind) -> Option<&'static str> {
    match k {
        Kind::Pig => Some("butchercraft:pig_hood"),
        Kind::Cow => Some("butchercraft:cow_hood"),
        Kind::Sheep => Some("butchercraft:sheep_hood"),
        Kind::Chicken => Some("butchercraft:chicken_mask"),
        _ => None,
    }
}

struct Farm {
    /// 牛的营养（原模组记在每头牛身上，一直一样，这里记一份）。
    care: f32,
}

impl AnimalExt for Farm {
    fn think(&mut self, at: Moment, h: &mut Herd, env: &Watcher, m: &mut Mob, step: u16) -> bool {
        if at != Moment::Herd || !env.seen {
            return false;
        }
        let away = env.pos.distance(m.pos);
        if away >= 10.0 || !hood(m.kind).is_some_and(|h| env.worn.contains(&Some(h))) {
            return false;
        }
        // 牵走过的不再自己消失
        m.set(flag::KEEP, true);
        m.act = Act::Follow;
        if away > 2.5 {
            let k = m.kind.spec().tempt;
            h.go(m, env.pos, k.max(1.0f32.min(k + 0.2)), true);
        } else {
            h.stop(m);
        }
        h.look_at(m, env.eye, step);
        true
    }

    /// breedEvent：小牛要 4 倍时间长大，爹妈 600 刻就能再配；两头的营养加起来 ≥ 2 生双胞胎。
    fn born(&mut self, h: &mut Herd, m: &mut Mob, mate: usize, child: u32) {
        let Some(i) = h.find(child).filter(|&i| m.kind == Kind::Cow && h.list()[i].kind == Kind::Cow) else { return };
        let mut twin = h.list()[i].clone();
        h.list_mut()[i].age = -96000;
        h.list_mut()[mate].age = 600;
        m.age = 600;
        let n = self.care * 2.0;
        if n >= 2.0 {
            self.care = 0.9;
            (twin.pos, twin.age) = (m.pos, -24000);
            h.add(twin);
        } else {
            self.care += self.care / 2.0;
        }
    }
}

pub fn register(r: &mut Registrar) {
    r.animal_ext(|| Box::new(Farm { care: 0.3 }));
}
