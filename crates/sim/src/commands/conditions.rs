//! 谓词（openspec 变更 commands-chat，design.md D5），照原版 26.3 `world/level/storage/loot/predicates` 里数值提供器用得到、
//! 又不牵涉物品和实体谓词的几种。别的种类读的时候报"还没有"，引用它们的提供器也不载入。

use super::numbers::{Kind, Num, NumCtx, Ref, Who, field, id_of, list, opt, reference, refs_of as num_refs, type_of};
use super::nbt::Tag;
use std::collections::BTreeSet;
use world::blocks::reg;

type Read<T> = Result<T, String>;

/// 一个谓词（`LootItemCondition`）。
#[derive(Clone, Debug)]
pub(crate) enum Cond {
    AllOf(Vec<Ref<Cond>>),
    AnyOf(Vec<Ref<Cond>>),
    Inverted(Ref<Cond>),
    RandomChance(Ref<Num>),
    MatchBlock { blocks: Option<Vec<String>>, state: Vec<(String, State)> },
    /// 只有主世界的钟（`clock` 是 `minecraft:overworld`），别的钟不走，是 0。
    TimeCheck { overworld: bool, period: Option<i64>, value: Range },
    WeatherCheck { raining: Option<bool>, thundering: Option<bool> },
    IntCheck(Ref<Num>, Range),
    FloatCheck(Ref<Num>, Range),
    EntityScores { who: Who, scores: Vec<(String, Range)> },
}

/// 方块属性要是什么（`StatePropertiesPredicate.ValueMatcher`）。
#[derive(Clone, Debug)]
pub(crate) enum State {
    Is(String),
    Between(Option<String>, Option<String>),
}

/// `IntRangePredicate`、`FloatRangePredicate`
#[derive(Clone, Debug)]
pub(crate) enum Range {
    Point(Ref<Num>),
    Line(Option<Ref<Num>>, Option<Ref<Num>>),
}

impl Range {
    fn read(t: &Tag, kind: Kind) -> Read<Self> {
        let num = |t: &Tag| reference(t, |t| Num::read(t, kind));
        num(t).map(Range::Point).or_else(|e| match t {
            Tag::Compound(m) if !m.contains_key("type") => Ok(Range::Line(m.get("min").map(num).transpose()?, m.get("max").map(num).transpose()?)),
            _ => Err(e),
        })
    }

    fn refs(&self, kind: Kind, out: &mut BTreeSet<(Kind, String)>) {
        match self {
            Range::Point(r) => num_refs(r, kind, out),
            Range::Line(a, b) => a.iter().chain(b).for_each(|r| num_refs(r, kind, out)),
        }
    }
}

fn boolean(t: &Tag, k: &str) -> Read<Option<bool>> {
    opt(t, k).map(|v| v.as_f64().map(|v| v != 0.0).ok_or_else(|| format!("{k} 不是真假"))).transpose()
}

impl Cond {
    /// `LootItemCondition.DIRECT_CODEC`
    pub fn read(t: &Tag) -> Read<Cond> {
        let float = |k: &str| reference(field(t, k)?, |t| Num::read(t, Kind::Float));
        Ok(match type_of(t)? {
            "all_of" => Cond::AllOf(terms(t)?),
            "any_of" => Cond::AnyOf(terms(t)?),
            "inverted" => Cond::Inverted(reference(field(t, "term")?, Cond::read)?),
            "random_chance" => Cond::RandomChance(float("chance")?),
            "match_block" => {
                if let Some(k) = ["nbt", "components", "predicates"].into_iter().find(|k| opt(t, k).is_some()) {
                    return Err(format!("引擎还没有 match_block 的 {k}"));
                }
                let name = |t: &Tag| {
                    let s = t.as_str().ok_or("blocks 里有不是名字的")?;
                    match s.strip_prefix('#') {
                        Some(tag) => id_of(tag).map(|i| format!("#{i}")),
                        None => id_of(s),
                    }
                };
                let blocks = match opt(t, "blocks") {
                    None => None,
                    Some(Tag::List(l)) => Some(l.iter().map(name).collect::<Read<_>>()?),
                    Some(one) => Some(vec![name(one)?]),
                };
                let word = |m: &Tag, k: &str| opt(m, k).map(|v| v.as_str().map(str::to_string).ok_or_else(|| format!("{k} 不是字"))).transpose();
                let state = match opt(t, "state") {
                    None => Vec::new(),
                    Some(Tag::Compound(m)) => m
                        .iter()
                        .map(|(k, v)| {
                            Ok((k.clone(), match v {
                                Tag::String(s) => State::Is(s.clone()),
                                Tag::Compound(_) => State::Between(word(v, "min")?, word(v, "max")?),
                                _ => return Err(format!("state 的 {k} 写得不对")),
                            }))
                        })
                        .collect::<Read<_>>()?,
                    Some(_) => return Err("state 写得不对".into()),
                };
                Cond::MatchBlock { blocks, state }
            }
            "time_check" => {
                let clock = id_of(field(t, "clock")?.as_str().ok_or("clock 不是名字")?)?;
                if !matches!(clock.as_str(), "minecraft:overworld" | "minecraft:the_end") {
                    return Err(format!("没有 {clock} 这个钟"));
                }
                let period = opt(t, "period").map(|p| p.as_f64().map(|_| p.as_i64()).ok_or("period 不是数")).transpose()?;
                Cond::TimeCheck { overworld: clock == "minecraft:overworld", period, value: Range::read(field(t, "value")?, Kind::Int)? }
            }
            "weather_check" => Cond::WeatherCheck { raining: boolean(t, "raining")?, thundering: boolean(t, "thundering")? },
            "int_value_check" => Cond::IntCheck(reference(field(t, "value")?, |t| Num::read(t, Kind::Int))?, Range::read(field(t, "test")?, Kind::Int)?),
            "float_value_check" => Cond::FloatCheck(float("value")?, Range::read(field(t, "test")?, Kind::Float)?),
            "entity_scores" => {
                let Tag::Compound(m) = field(t, "scores")? else { return Err("scores 写得不对".into()) };
                let scores = m.iter().map(|(k, v)| Ok((k.clone(), Range::read(v, Kind::Int)?))).collect::<Read<_>>()?;
                Cond::EntityScores { who: Who::read(field(t, "entity")?.as_str().ok_or("entity 不是字")?)?, scores }
            }
            k => return Err(format!("引擎还没有谓词 {k}")),
        })
    }

    pub fn refs(&self, out: &mut BTreeSet<(Kind, String)>) {
        match self {
            Cond::AllOf(l) | Cond::AnyOf(l) => l.iter().for_each(|r| refs_of(r, out)),
            Cond::Inverted(r) => refs_of(r, out),
            Cond::RandomChance(n) => num_refs(n, Kind::Float, out),
            Cond::MatchBlock { .. } | Cond::WeatherCheck { .. } => {}
            Cond::TimeCheck { value, .. } => value.refs(Kind::Int, out),
            Cond::IntCheck(n, r) => {
                num_refs(n, Kind::Int, out);
                r.refs(Kind::Int, out);
            }
            Cond::FloatCheck(n, r) => {
                num_refs(n, Kind::Float, out);
                r.refs(Kind::Float, out);
            }
            Cond::EntityScores { scores, .. } => scores.iter().for_each(|(_, r)| r.refs(Kind::Int, out)),
        }
    }
}

/// `CompositeLootItemCondition`
fn terms(t: &Tag) -> Read<Vec<Ref<Cond>>> {
    list(t, "terms", Cond::read)
}

pub(super) fn refs_of(r: &Ref<Cond>, out: &mut BTreeSet<(Kind, String)>) {
    match r {
        Ref::Name(n) => {
            out.insert((Kind::Predicate, n.clone()));
        }
        Ref::Inline(c) => c.refs(out),
    }
}

impl<'a> NumCtx<'a> {
    pub fn test_ref(&mut self, r: &'a Ref<Cond>) -> bool {
        let c = match r {
            Ref::Inline(c) => Some(&**c),
            Ref::Name(id) => self.book.numbers.predicate(id),
        };
        c.is_some_and(|c| self.test(c))
    }

    pub fn test(&mut self, c: &'a Cond) -> bool {
        self.bounded(|cx| Ok(cx.eval_condition(c))).unwrap_or(false)
    }

    fn eval_condition(&mut self, c: &'a Cond) -> bool {
        match c {
            Cond::AllOf(l) => l.iter().all(|r| self.test_ref(r)),
            Cond::AnyOf(l) => l.iter().any(|r| self.test_ref(r)),
            Cond::Inverted(r) => !self.test_ref(r),
            Cond::RandomChance(n) => {
                let p = self.float_or_zero(n);
                self.next_float() < p
            }
            Cond::MatchBlock { blocks, state } => {
                let Some(id) = self.block else { return false };
                let name = reg().block_ident(id).as_str();
                let is = |b: &String| match b.strip_prefix('#') {
                    Some(tag) => self.book.block(tag).is_some_and(|m| m.has_block(id)),
                    None => b == name,
                };
                blocks.as_ref().is_none_or(|l| l.iter().any(is)) && state.iter().all(|(k, want)| reg().get(id, k).is_some_and(|have| want.fits(have)))
            }
            Cond::TimeCheck { overworld, period, value } => {
                let time = if *overworld { self.clock } else { 0 };
                // `period` 是 0 时原版抛异常，当作不满足
                let time = match period {
                    Some(0) => return false,
                    Some(p) => time.wrapping_rem(*p),
                    None => time,
                };
                self.int_in(value, time as i32)
            }
            Cond::WeatherCheck { raining, thundering } => raining.is_none_or(|r| r == self.raining) && thundering.is_none_or(|t| t == self.thundering),
            Cond::IntCheck(n, r) => {
                let v = self.int_or_zero(n);
                self.int_in(r, v)
            }
            Cond::FloatCheck(n, r) => {
                let v = self.float_or_zero(n);
                match r {
                    Range::Point(p) => self.float_or_zero(p) == v,
                    Range::Line(a, b) => a.as_ref().is_none_or(|a| v >= self.float_or_zero(a)) && b.as_ref().is_none_or(|b| v <= self.float_or_zero(b)),
                }
            }
            Cond::EntityScores { who, scores } => {
                let Some(who) = self.holder(*who).map(str::to_string) else { return false };
                scores.iter().all(|(o, r)| match self.scoreboard.get(&who, o) {
                    Some(v) => self.int_in(r, v),
                    None => false,
                })
            }
        }
    }

    fn int_in(&mut self, r: &'a Range, v: i32) -> bool {
        match r {
            Range::Point(p) => self.int_or_zero(p) == v,
            Range::Line(a, b) => a.as_ref().is_none_or(|a| v >= self.int_or_zero(a)) && b.as_ref().is_none_or(|b| v <= self.int_or_zero(b)),
        }
    }
}

impl State {
    /// 范围只比整数的属性；别的属性写范围算不满足。
    fn fits(&self, have: &str) -> bool {
        match self {
            State::Is(s) => s == have,
            State::Between(a, b) => {
                let Ok(v) = have.parse::<i32>() else { return a.is_none() && b.is_none() };
                let side = |s: &Option<String>, ok: fn(i32, i32) -> bool| s.as_ref().is_none_or(|s| s.parse().is_ok_and(|w| ok(v, w)));
                side(a, |v, w| v >= w) && side(b, |v, w| v <= w)
            }
        }
    }
}
