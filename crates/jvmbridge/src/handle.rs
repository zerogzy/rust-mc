//! 物品带的数据过桥时的句柄（openspec 变更 item-data-ownership，design.md D6、D11）。
//!
//! 内容相同的数据是同一个句柄，所以 Java 比两个数就是比内容。0 是没有数据。
//!
//! 每个句柄记着给过 Java 几次。Java 收到一次就记一次（`rmc.bridge.ItemData`），不用了把收过的次数一起还回来，
//! 还清了才放开数据：正在路上的那一次没算进还的次数里，所以不会提前放开。号码不重用，Java 留着的旧号码不会指到别的数据上。

use sim::item::{Data, Stack};
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

#[derive(Default)]
struct Handles {
    /// 句柄 → 数据、给出去还没还的次数。
    data: HashMap<i32, (Data, i64)>,
    of: HashMap<Data, i32>,
    last: i32,
}

impl Handles {
    fn next(&mut self) -> Result<i32, String> {
        self.last = self.last.checked_add(1).ok_or("物品数据的句柄编号已用尽")?;
        Ok(self.last)
    }

    fn give(&mut self, d: &Data) -> Result<i32, String> {
        if let Some(&n) = self.of.get(d) {
            let (_, times) = self.data.get_mut(&n).ok_or("物品数据的句柄表不一致")?;
            *times = times.checked_add(1).ok_or("物品数据的句柄发放次数已用尽")?;
            return Ok(n);
        }
        let n = self.next()?;
        self.data.insert(n, (d.clone(), 1));
        self.of.insert(d.clone(), n);
        Ok(n)
    }
}

static HANDLES: Mutex<Option<Handles>> = Mutex::new(None);

fn table() -> MutexGuard<'static, Option<Handles>> {
    HANDLES.lock().unwrap_or_else(|e| e.into_inner())
}

/// 给 Java 一次。返回的数必须交到 Java 手里，那边收下时记一次（`ItemData.of`）。
fn give(d: &Data) -> Result<i32, String> {
    if d.is_none() {
        return Ok(0);
    }
    table().get_or_insert_default().give(d)
}

/// 一次交给 Java 的句柄。交接前出错时，只撤销这一批的发放次数。
#[derive(Default)]
pub(crate) struct Pending {
    ids: Vec<i32>,
}

impl Pending {
    pub(crate) fn give(&mut self, d: &Data) -> Result<i32, String> {
        let n = give(d)?;
        if n != 0 {
            self.ids.push(n);
        }
        Ok(n)
    }

    /// 本地返回值已准备好，或即将开始调用 Java；之后由 Java 归还。
    pub(crate) fn handoff(mut self) {
        self.ids.clear();
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        for n in self.ids.drain(..) {
            let _ = take_back(n, 1);
        }
    }
}

/// Java 还回来 `times` 次。
pub fn take_back(n: i32, times: i64) -> Result<(), String> {
    let mut h = table();
    let gone = h.as_mut().and_then(|h| {
        let left = &mut h.data.get_mut(&n)?.1;
        *left -= times;
        if *left > 0 {
            return Some(None);
        }
        let (d, left) = h.data.remove(&n)?;
        h.of.remove(&d);
        Some(Some((d, left)))
    });
    // 数据在锁外面放开
    drop(h);
    match gone {
        None => Err(format!("还回来的物品数据的句柄 {n} 不存在")),
        Some(Some((_, left))) if left < 0 => Err(format!("物品数据的句柄 {n} 多还了 {} 次", -left)),
        Some(_) => Ok(()),
    }
}

pub fn data(n: i32) -> Result<Data, String> {
    if n == 0 {
        return Ok(Data::default());
    }
    table().as_ref().and_then(|h| h.data.get(&n)).map(|(d, _)| d.clone()).ok_or_else(|| format!("物品数据的句柄 {n} 不存在"))
}

/// 手里的一叠过桥是四个数：物品编号或 -1、数量、磨损、数据的句柄（给 Java 一次）。
pub(crate) fn held(s: Option<&Stack>, pending: &mut Pending) -> Result<[i32; 4], String> {
    match s {
        Some(s) => Ok([s.id as i32, s.count as i32, s.damage as i32, pending.give(&s.data)?]),
        None => Ok([-1, 0, 0, 0]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::item::Name;

    fn named(t: &str) -> Data {
        Stack::new(3, 1).with_title(Name::new(t)).data
    }

    #[test]
    fn equal_data_has_one_handle() {
        let (a, b) = (give(&named("句柄甲")).unwrap(), give(&named("句柄乙")).unwrap());
        assert_eq!(Ok(a), give(&named("句柄甲")));
        assert!(a > 0 && b > 0 && a != b);
        assert_eq!(data(a), Ok(named("句柄甲")));
        assert_eq!((give(&Data::default()), data(0)), (Ok(0), Ok(Data::default())));
        assert!(data(-1).is_err() && data(i32::MAX).is_err());
    }

    #[test]
    fn handle_lives_until_every_give_is_returned() {
        let n = give(&named("句柄丙")).unwrap();
        assert_eq!((give(&named("句柄丙")), give(&named("句柄丙"))), (Ok(n), Ok(n)));
        // Java 收过两次就不用了，第三次还在路上
        assert_eq!(take_back(n, 2), Ok(()));
        assert_eq!(data(n), Ok(named("句柄丙")));
        assert_eq!(take_back(n, 1), Ok(()));
        assert!(data(n).is_err());
        assert!(take_back(n, 1).is_err());
        assert_ne!(give(&named("句柄丙")).unwrap(), n, "号码不重用");
    }

    #[test]
    fn returning_too_often_is_reported() {
        let n = give(&named("句柄丁")).unwrap();
        assert!(take_back(n, 2).unwrap_err().contains("多还了 1 次"));
        assert!(data(n).is_err());
    }

    #[test]
    fn pre_dispatch_error_rolls_back_only_its_batch() {
        let shared = named("交接过的数据");
        let fresh = named("这一批才发的数据");
        let mut earlier = Pending::default();
        let old = earlier.give(&shared).unwrap();
        earlier.handoff();

        let mut new = 0;
        let mut prepare = || -> Result<(), String> {
            let mut pending = Pending::default();
            assert_eq!(pending.give(&shared), Ok(old));
            assert_eq!(pending.give(&shared), Ok(old));
            new = pending.give(&fresh)?;
            assert!(new > 0 && new != old);
            assert_eq!(pending.give(&fresh), Ok(new));
            assert_eq!(data(new), Ok(fresh.clone()));
            Err("注入调用前的错误".into())
        };
        assert_eq!(prepare(), Err("注入调用前的错误".into()));
        assert!(data(new).is_err());
        assert_eq!(data(old), Ok(shared));
        assert_eq!(take_back(old, 1), Ok(()));
        assert!(data(old).is_err());
    }

    #[test]
    fn exhausted_counter_cannot_reuse_a_number() {
        let mut h = Handles { last: i32::MAX - 1, ..Handles::default() };
        let d = named("最后一个编号");
        assert_eq!(h.give(&d), Ok(i32::MAX));
        assert!(h.give(&named("编号已用尽")).is_err());
        assert_eq!(h.give(&d), Ok(i32::MAX));
        // 模拟 Java 归还全部次数，最后一个编号也不能再次发放。
        h.data.clear();
        h.of.clear();
        assert!(h.give(&d).is_err());
        assert!(h.data.is_empty() && h.of.is_empty());
    }
}
