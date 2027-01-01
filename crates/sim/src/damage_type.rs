//! 按数据来的伤害种类（openspec 变更 commands-entity-actions design.md D1），照原版 26.3 `world/damagesource/{DamageType,
//! DamageScaling,DamageEffects}` 和 `tags/DamageTypeTags`。引擎自己造成的伤害还是 [`Cause`] 里写死的那些；
//! `damage` 命令用 [`Cause::Typed`]，护甲、难度、规则这些照这里的标签算。

use crate::mob::Kind;
use crate::vitals::Cause;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock, PoisonError};

/// 引擎看的标签（不带 `minecraft:`）。
pub const TAGS: [&str; 16] = [
    "burn_from_stepping",
    "bypasses_armor",
    "damages_helmet",
    "bypasses_cooldown",
    "bypasses_effects",
    "bypasses_enchantments",
    "bypasses_invulnerability",
    "bypasses_resistance",
    "bypasses_shield",
    "is_drowning",
    "is_explosion",
    "is_fall",
    "is_fire",
    "is_freezing",
    "is_projectile",
    "no_knockback",
];

/// 随不随难度变（`DamageScaling`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scaling {
    Never,
    /// 凶手是玩家以外的活物时才变。
    ByMob,
    Always,
}

impl Scaling {
    pub fn named(s: &str) -> Option<Self> {
        Some(match s {
            "never" => Self::Never,
            "when_caused_by_living_non_player" => Self::ByMob,
            "always" => Self::Always,
            _ => return None,
        })
    }
}

/// 玩家挨打的声音（`DamageEffects`）。
pub fn sound(effects: &str) -> Option<&'static str> {
    Some(match effects {
        "hurt" => "entity.player.hurt",
        "thorns" => "enchant.thorns.hit",
        "drowning" => "entity.player.hurt_drown",
        "burning" => "entity.player.hurt_on_fire",
        "poking" => "entity.player.hurt_sweet_berry_bush",
        "freezing" => "entity.player.hurt_freeze",
        _ => return None,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct DamageType {
    /// 完整 id。
    pub id: String,
    pub message_id: String,
    pub exhaustion: f32,
    pub scaling: Scaling,
    pub sound: &'static str,
    /// 死亡消息是“刻意的游戏设计”那种（`DeathMessageType.INTENTIONAL_GAME_DESIGN`）。
    pub intentional: bool,
    /// [`TAGS`] 里有它的那些。
    pub tags: Vec<&'static str>,
}

impl Eq for DamageType {}

impl DamageType {
    pub fn is(&self, tag: &str) -> bool {
        self.tags.contains(&tag)
    }
}

/// 谁打的。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Nobody,
    Player,
    Mob(Kind),
}

/// 一次按种类来的伤害。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Typed {
    pub ty: &'static DamageType,
    pub by: By,
}

impl Typed {
    /// `DamageSource.scalesWithDifficulty`
    pub fn scales(self) -> bool {
        match self.ty.scaling {
            Scaling::Never => false,
            Scaling::ByMob => matches!(self.by, By::Mob(_)),
            Scaling::Always => true,
        }
    }
}

/// `damageSources().indirectMagic(药水, 扔的人)`。
pub fn indirect_magic(by: By) -> Cause {
    static TY: OnceLock<&'static DamageType> = OnceLock::new();
    let ty = TY.get_or_init(|| vanilla().iter().find(|t| t.id == "minecraft:indirect_magic").expect("原版的伤害种类里有它"));
    Cause::Typed(Typed { ty, by })
}

/// 发射器射的箭，没有射的人：原版是 `damageSources().arrow(箭, 箭)`，死亡消息里写箭，由算伤害的那边接上。
pub fn arrow() -> Cause {
    static TY: OnceLock<&'static DamageType> = OnceLock::new();
    let ty = TY.get_or_init(|| vanilla().iter().find(|t| t.id == "minecraft:arrow").expect("原版的伤害种类里有它"));
    Cause::Typed(Typed { ty, by: By::Nobody })
}

/// 原版的 51 种（`tools/命令导出/damage_types.py` 导出），按 id 排。
pub fn vanilla() -> &'static [DamageType] {
    static ALL: OnceLock<Vec<DamageType>> = OnceLock::new();
    ALL.get_or_init(|| {
        let one = |l: &str| {
            let w: Vec<&str> = l.split(' ').collect();
            let [name, message, exhaustion, scaling, effects, death, tags] = w[..] else { return None };
            Some(DamageType {
                id: format!("minecraft:{name}"),
                message_id: message.to_string(),
                exhaustion: exhaustion.parse().ok()?,
                scaling: Scaling::named(scaling)?,
                sound: sound(effects)?,
                intentional: death == "intentional_game_design",
                tags: TAGS.into_iter().filter(|t| tags.split(',').any(|x| x == *t)).collect(),
            })
        };
        include_str!("../data/vanilla_damage_types.txt").lines().filter_map(one).collect()
    })
}

/// 原版的全部伤害种类标签（不只 [`TAGS`]），完整的名字 → 成员的完整 id。导出的表里嵌套的已经展开，
/// 所以没有官方 jar 时，数据包改了 `bypasses_armor` 这类标签，套着它的 `bypasses_shield` 不跟着变。
pub fn vanilla_tags() -> HashMap<String, Vec<String>> {
    // 导出的表里没有没成员的标签：26.3 只有 `bypasses_cooldown`，它在 [`TAGS`] 里
    let mut all: HashMap<String, Vec<String>> = TAGS.iter().map(|t| (format!("minecraft:{t}"), Vec::new())).collect();
    for l in include_str!("../data/vanilla_damage_types.txt").lines() {
        let (Some((name, _)), Some((_, tags))) = (l.split_once(' '), l.rsplit_once(' ')) else { continue };
        for t in tags.split(',').filter(|t| *t != "-") {
            all.entry(format!("minecraft:{t}")).or_default().push(format!("minecraft:{name}"));
        }
    }
    all
}

/// 换成一直在的一份。内容一样的只留一份，重载数据包不会越攒越多。
pub fn intern(t: DamageType) -> &'static DamageType {
    static ALL: Mutex<Vec<&'static DamageType>> = Mutex::new(Vec::new());
    let mut all = ALL.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(old) = all.iter().find(|x| ***x == t) {
        return old;
    }
    let t: &'static DamageType = Box::leak(Box::new(t));
    all.push(t);
    t
}

impl Cause {
    fn tagged(self, tag: &str) -> bool {
        matches!(self, Cause::Typed(t) if t.ty.is(tag))
    }

    /// 创造、旁观也挡不住。
    pub fn bypasses_invulnerability(self) -> bool {
        self == Cause::Void || self.tagged("bypasses_invulnerability")
    }

    /// 抗性提升减不了。
    pub fn bypasses_resistance(self) -> bool {
        matches!(self, Cause::Void | Cause::Starve) || self.tagged("bypasses_resistance") || self.tagged("bypasses_effects")
    }

    /// 附魔的保护减不了：饿的、监守者的声波（标签 `bypasses_effects`、`bypasses_enchantments`）。
    pub fn bypasses_enchantments(self) -> bool {
        self == Cause::Starve || self.tagged("bypasses_effects") || self.tagged("bypasses_enchantments")
    }

    /// 不看受伤冷却。
    pub fn bypasses_cooldown(self) -> bool {
        self.tagged("bypasses_cooldown")
    }

    /// 抗火挡得掉。
    pub fn is_fire(self) -> bool {
        matches!(self, Cause::InFire | Cause::OnFire | Cause::Lava) || self.tagged("is_fire")
    }

    pub fn is_explosion(self) -> bool {
        self == Cause::Explosion || self.tagged("is_explosion")
    }

    /// 归游戏规则 `fire_damage` 管的。
    pub(crate) fn rule_fire(self) -> bool {
        matches!(self, Cause::InFire | Cause::OnFire | Cause::Lava | Cause::HotFloor) || self.tagged("is_fire")
    }

    pub(crate) fn rule_fall(self) -> bool {
        matches!(self, Cause::Fall | Cause::Stalagmite) || self.tagged("is_fall")
    }

    pub(crate) fn rule_drown(self) -> bool {
        self == Cause::Drown || self.tagged("is_drowning")
    }

    pub(crate) fn rule_freeze(self) -> bool {
        self == Cause::Freeze || self.tagged("is_freezing")
    }

    /// 打玩家时随难度变。
    pub(crate) fn scales(self) -> bool {
        match self {
            Cause::Mob(_) | Cause::Arrow(_) | Cause::Explosion => true,
            Cause::Typed(t) => t.scales(),
            _ => false,
        }
    }

    /// 是哪种生物打的。
    pub fn mob(self) -> Option<Kind> {
        match self {
            Cause::Mob(k) | Cause::Arrow(k) | Cause::Typed(Typed { by: By::Mob(k), .. }) => Some(k),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vanilla_table_is_whole() {
        assert_eq!(vanilla().len(), 51);
        let get = |n: &str| vanilla().iter().find(|t| t.id == n).unwrap();
        // 对着官方 jar 的 damage_type/lava.json、sonic_boom.json 和 tags/damage_type/
        let lava = get("minecraft:lava");
        assert_eq!((lava.message_id.as_str(), lava.exhaustion, lava.scaling, lava.sound), ("lava", 0.1, Scaling::ByMob, "entity.player.hurt_on_fire"));
        assert_eq!(lava.tags, ["bypasses_shield", "is_fire", "no_knockback"]);
        assert_eq!((get("minecraft:sonic_boom").scaling, get("minecraft:sonic_boom").is("bypasses_armor")), (Scaling::Always, true));
        // 官方 jar 的 tags/damage_type/ 有 36 个，没成员的只有一个
        let tags = vanilla_tags();
        assert_eq!(tags.len(), 36);
        assert_eq!(tags.iter().filter(|t| t.1.is_empty()).map(|t| t.0.as_str()).collect::<Vec<_>>(), ["minecraft:bypasses_cooldown"]);
        assert_eq!(tags["minecraft:is_lightning"], ["minecraft:lightning_bolt"]);
        // 引擎写死的那些，标签和原版的一致
        for c in [Cause::Fall, Cause::Lava, Cause::OnFire, Cause::Drown, Cause::Void, Cause::Magic, Cause::Cactus, Cause::Freeze, Cause::Generic, Cause::PlayerAttack] {
            assert_eq!(c.bypasses_armor(), get(c.kind_id()).is("bypasses_armor"), "{c:?}");
        }
    }

    #[test]
    fn same_type_is_kept_once() {
        let t = vanilla()[0].clone();
        assert!(std::ptr::eq(intern(t.clone()), intern(t.clone())));
        assert!(!std::ptr::eq(intern(t.clone()), intern(DamageType { exhaustion: 9.0, ..t })));
    }
}
