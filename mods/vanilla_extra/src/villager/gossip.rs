//! 闲话：村民记着谁做过什么，碰面时互相传。
//!
//! 照抄原版 26.3 net/minecraft/world/entity/ai/gossip/{GossipType,GossipContainer}.java
//! 改动：按 UUID 排着存（原版是散列表，次序不定）。

use modapi::serde_json::{Value, json};
use std::collections::BTreeMap;

pub type Uuid = [i32; 4];

/// `GossipType`
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum GossipType {
    MajorNegative,
    MinorNegative,
    MinorPositive,
    MajorPositive,
    Trading,
}

use GossipType::*;

/// 低于这个数就忘了（`GossipContainer.DISCARD_THRESHOLD`）。
const DISCARD_THRESHOLD: i32 = 2;

impl GossipType {
    pub const ALL: [Self; 5] = [MajorNegative, MinorNegative, MinorPositive, MajorPositive, Trading];

    fn id(self) -> &'static str {
        match self {
            MajorNegative => "major_negative",
            MinorNegative => "minor_negative",
            MinorPositive => "minor_positive",
            MajorPositive => "major_positive",
            Trading => "trading",
        }
    }

    /// (`weight`, `max`, `decayPerDay`, `decayPerTransfer`)
    fn numbers(self) -> (i32, i32, i32, i32) {
        match self {
            MajorNegative => (-5, 100, 10, 10),
            MinorNegative => (-1, 200, 20, 20),
            MinorPositive => (1, 25, 1, 5),
            MajorPositive => (5, 20, 0, 20),
            Trading => (1, 25, 2, 20),
        }
    }
}

/// `GossipContainer`
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gossips(BTreeMap<Uuid, BTreeMap<GossipType, i32>>);

impl Gossips {
    /// `getReputation`
    pub fn reputation(&self, who: Uuid) -> i32 {
        self.0.get(&who).map_or(0, weighted)
    }

    pub fn value(&self, who: Uuid, ty: GossipType) -> i32 {
        self.0.get(&who).and_then(|m| m.get(&ty)).copied().unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn add(&mut self, who: Uuid, ty: GossipType, amount: i32) {
        let v = self.0.entry(who).or_default().entry(ty).or_insert(0);
        // `mergeValuesForAddition`、`makeSureValueIsntTooLowOrTooHigh`
        *v = (*v + amount).min(ty.numbers().1);
        self.tidy();
    }

    /// `decay`：过了一天。
    pub fn decay(&mut self) {
        for m in self.0.values_mut() {
            m.iter_mut().for_each(|(ty, v)| *v -= ty.numbers().2);
        }
        self.tidy();
    }

    /// `transferFrom`：从 `other` 听来最多 `max` 条，越要紧的越容易听到。返回听来几条。`random` 是 `nextInt(n)`。
    pub fn transfer_from(&mut self, other: &Self, max: usize, random: &mut dyn FnMut(i32) -> i32) -> usize {
        let all: Vec<(Uuid, GossipType, i32)> = other.0.iter().flat_map(|(w, m)| m.iter().map(|(t, v)| (*w, *t, *v))).collect();
        // `selectGossipsForTransfer`
        let mut sums = Vec::with_capacity(all.len());
        let mut sum = 0;
        for (_, ty, v) in &all {
            sum += (v * ty.numbers().0).abs();
            sums.push(sum - 1);
        }
        let mut picked = std::collections::BTreeSet::new();
        if !all.is_empty() {
            for _ in 0..max {
                let roll = random(sum);
                picked.insert(sums.partition_point(|&s| s < roll));
            }
        }
        for &i in &picked {
            let (who, ty, v) = all[i];
            let v = v - ty.numbers().3;
            if v >= DISCARD_THRESHOLD {
                let have = self.0.entry(who).or_default().entry(ty).or_insert(0);
                *have = (*have).max(v);
            }
        }
        picked.len()
    }

    /// 忘掉太小的（`EntityGossips.isEmpty`、`unpack` 里的过滤）。
    fn tidy(&mut self) {
        for m in self.0.values_mut() {
            m.retain(|_, v| *v >= DISCARD_THRESHOLD);
        }
        self.0.retain(|_, m| !m.is_empty());
    }

    /// `GossipContainer.CODEC`：`[{Target, Type, Value}]`
    pub fn save(&self) -> Value {
        self.0.iter().flat_map(|(w, m)| m.iter().map(move |(t, v)| json!({ "Target": w, "Type": t.id(), "Value": v }))).collect()
    }

    pub fn read(v: &Value) -> Self {
        let mut out = Self::default();
        for g in v.as_array().into_iter().flatten() {
            let who: Option<Vec<i32>> = g.get("Target").and_then(Value::as_array).map(|l| l.iter().filter_map(|n| n.as_i64().map(|n| n as i32)).collect());
            let ty = g.get("Type").and_then(Value::as_str).and_then(|s| GossipType::ALL.into_iter().find(|t| t.id() == s));
            let value = g.get("Value").and_then(Value::as_i64);
            // `ExtraCodecs.POSITIVE_INT`；太大的夹到上限，加起来不会溢出
            if let (Some(Ok(who)), Some(ty), Some(value)) = (who.map(Uuid::try_from), ty, value.filter(|v| *v > 0)) {
                out.0.entry(who).or_default().insert(ty, value.min(ty.numbers().1 as i64) as i32);
            }
        }
        out
    }
}

fn weighted(m: &BTreeMap<GossipType, i32>) -> i32 {
    m.iter().map(|(t, v)| v * t.numbers().0).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANN: Uuid = [1, 2, 3, 4];
    const BOB: Uuid = [5, 6, 7, 8];

    #[test]
    fn a_hit_costs_twenty_five_and_a_murder_five_times_that() {
        let mut g = Gossips::default();
        g.add(ANN, MinorNegative, 25);
        g.add(BOB, MajorNegative, 25);
        assert_eq!((g.reputation(ANN), g.reputation(BOB)), (-25, -125));
    }

    #[test]
    fn trading_stops_at_its_cap() {
        let mut g = Gossips::default();
        (0..40).for_each(|_| g.add(ANN, Trading, 2));
        assert_eq!(g.reputation(ANN), 25);
    }

    #[test]
    fn only_curing_never_fades() {
        let mut g = Gossips::default();
        g.add(ANN, MajorPositive, 20);
        g.add(ANN, MinorPositive, 25);
        g.add(BOB, Trading, 10);
        (0..30).for_each(|_| g.decay());
        assert_eq!((g.reputation(ANN), g.reputation(BOB)), (100, 0));
    }

    #[test]
    fn a_story_loses_strength_on_the_way() {
        let (mut teller, mut hearer) = (Gossips::default(), Gossips::default());
        teller.add(ANN, MinorNegative, 25);
        teller.add(BOB, MajorPositive, 20);
        let mut n = 0;
        let mut each = |max: i32| {
            n = (n + 37) % max;
            n
        };
        hearer.transfer_from(&teller, 10, &mut each);
        // 25 − 20；治好的恩情（20 − 20）传不出去
        assert_eq!((hearer.value(ANN, MinorNegative), hearer.value(BOB, MajorPositive)), (5, 0));
    }

    #[test]
    fn bad_values_in_a_save_are_dropped_or_capped() {
        let entry = |v: i64| json!({ "Target": ANN, "Type": "trading", "Value": v });
        let zero = Gossips::read(&json!([entry(0)]));
        assert!(zero.is_empty());
        assert_eq!(Gossips::read(&json!([entry(-5)])).value(ANN, Trading), 0);
        let mut huge = Gossips::read(&json!([entry(i64::MAX)]));
        assert_eq!(huge.value(ANN, Trading), 25);
        let mut last = |max: i32| max - 1;
        Gossips::default().transfer_from(&huge, 10, &mut last);
        Gossips::default().transfer_from(&zero, 10, &mut last);
        huge.add(ANN, Trading, 2);
        assert_eq!(huge.value(ANN, Trading), 25);
    }

    #[test]
    fn survives_a_round_trip() {
        let mut g = Gossips::default();
        g.add(ANN, Trading, 6);
        g.add(BOB, MinorNegative, 50);
        assert_eq!(Gossips::read(&g.save()), g);
    }
}
