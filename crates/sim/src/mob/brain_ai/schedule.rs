//! 作息（design.md D7）：一天里什么时候是什么活动。
//!
//! 26.3 里它是环境属性 `gameplay/villager_activity`、`gameplay/baby_villager_activity`，值在官方 jar 的
//! `data/minecraft/timeline/villager_schedule.json`；这里从那个文件读。

use super::Activity;
use serde_json::Value;
use std::sync::OnceLock;

/// `EnvironmentAttributes.VILLAGER_ACTIVITY`
pub const VILLAGER_ACTIVITY: &str = "minecraft:gameplay/villager_activity";
/// `EnvironmentAttributes.BABY_VILLAGER_ACTIVITY`
pub const BABY_VILLAGER_ACTIVITY: &str = "minecraft:gameplay/baby_villager_activity";

const FILE: &str = "data/minecraft/timeline/villager_schedule.json";

/// 作息里会出现的活动。
const KNOWN: [Activity; 5] = [Activity::IDLE, Activity::WORK, Activity::PLAY, Activity::REST, Activity::MEET];

/// 官方 jar 里的几条作息。装规则时读好（[`load`]），走刻的时候只查：打开官方 jar 要几百毫秒，不能放在刻里。
static ALL: OnceLock<Vec<(String, Schedule)>> = OnceLock::new();

/// 有登记了 `Brain` 的生物时把作息读进来，整个进程只读一次；读不了时写一条警告，都是空的。装规则时调；
/// 还没给过官方 jar 在哪时什么也不做（测试里规则可能先装好，建一局时再调一次）。
pub fn load() {
    if !modjar::official_given() || !crate::mob::types::all().iter().any(|t| t.builder.class.brain.is_some()) {
        return;
    }
    ALL.get_or_init(|| {
        let read = modjar::read_official(&[FILE.into()]).and_then(|mut l| l.pop()?);
        let parsed = read.ok_or_else(|| "官方 jar 里没有这个文件，或者没有官方 jar".to_string()).and_then(|b| Schedule::parse(&b));
        parsed.unwrap_or_else(|e| {
            world::log::warn(format!("作息 {FILE} 读不了，生物一直是闲着：{e}"));
            Vec::new()
        })
    });
}

/// 一条作息。
#[derive(Clone, Debug, PartialEq)]
pub struct Schedule {
    period: i64,
    /// 从第几刻起是什么活动，按时刻排。
    keyframes: Vec<(i64, Activity)>,
}

impl Schedule {
    /// 官方 jar 里叫 `name` 的那条；没有官方 jar、文件读不了时是 None。
    pub fn named(name: &str) -> Option<&'static Schedule> {
        ALL.get()?.iter().find(|s| s.0 == name).map(|s| &s.1)
    }

    fn parse(json: &[u8]) -> Result<Vec<(String, Schedule)>, String> {
        let v: Value = serde_json::from_slice(json).map_err(|e| e.to_string())?;
        let period = v["period_ticks"].as_i64().filter(|p| *p > 0).ok_or("period_ticks 不对")?;
        let tracks = v["tracks"].as_object().ok_or("没有 tracks")?;
        tracks
            .iter()
            .map(|(name, t)| {
                let frames = t["keyframes"].as_array().ok_or_else(|| format!("{name} 没有 keyframes"))?;
                let mut keyframes = frames
                    .iter()
                    .map(|k| {
                        let a = KNOWN.into_iter().find(|a| k["value"].as_str() == Some(a.0));
                        k["ticks"].as_i64().zip(a).ok_or_else(|| format!("{name} 里有一帧认不得：{k}"))
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                if keyframes.is_empty() {
                    return Err(format!("{name} 一帧也没有"));
                }
                keyframes.sort_by_key(|k| k.0);
                Ok((name.clone(), Schedule { period, keyframes }))
            })
            .collect()
    }

    /// 第 `day_time` 刻是什么活动（不取余的也行）；第一帧之前接着前一天最后那个。
    pub fn at(&self, day_time: i64) -> Activity {
        let t = day_time.rem_euclid(self.period);
        let i = self.keyframes.partition_point(|k| k.0 <= t);
        self.keyframes[if i == 0 { self.keyframes.len() - 1 } else { i - 1 }].1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO: &str = r#"{"period_ticks": 100, "tracks": {"a": {"keyframes": [{"ticks": 60, "value": "minecraft:rest"}, {"ticks": 10, "value": "minecraft:work"}]}}}"#;

    #[test]
    fn before_the_first_keyframe_is_yesterdays_last() {
        let s = &Schedule::parse(TWO.as_bytes()).unwrap()[0].1;
        let got = [0, 9, 10, 59, 60, 99, 110, -1].map(|t| s.at(t));
        use Activity as A;
        assert_eq!(got, [A::REST, A::REST, A::WORK, A::WORK, A::REST, A::REST, A::WORK, A::REST]);
    }

    #[test]
    fn bad_files_are_errors() {
        for (from, to) in [("100", "0"), ("minecraft:work", "minecraft:nap"), ("\"tracks\"", "\"x\""), ("}}}", "")] {
            assert!(Schedule::parse(TWO.replace(from, to).as_bytes()).is_err(), "{from} 换成 {to} 应报错");
        }
    }
}
