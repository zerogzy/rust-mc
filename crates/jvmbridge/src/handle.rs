//! 物品带的数据过桥时的句柄（openspec 变更 item-data-ownership，design.md D6）。
//!
//! 内容相同的数据是同一个句柄，所以 Java 比两个数就是比内容。0 是没有数据。
//!
//! 每个句柄记着给过 Java 几次。Java 收到一次就记一次（`rmc.bridge.ItemData`），不用了把收过的次数一起还回来，
//! 还清了才放开数据：正在路上的那一次没算进还的次数里，所以不会提前放开。号码不重用，Java 留着的旧号码不会指到别的数据上。

use sim::item::{Data, Slot, Stack};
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
    fn next(&mut self) -> i32 {
        loop {
            self.last = self.last.checked_add(1).unwrap_or(1);
            if !self.data.contains_key(&self.last) {
                return self.last;
            }
        }
    }
}

static HANDLES: Mutex<Option<Handles>> = Mutex::new(None);

fn table() -> MutexGuard<'static, Option<Handles>> {
    HANDLES.lock().unwrap_or_else(|e| e.into_inner())
}

/// 给 Java 一次。返回的数必须交到 Java 手里，那边收下时记一次（`ItemData.of`）。
pub fn give(d: &Data) -> i32 {
    if d.is_none() {
        return 0;
    }
    let mut h = table();
    let h = h.get_or_insert_default();
    if let Some(&n) = h.of.get(d) {
        h.data.get_mut(&n).expect("两张表一起改").1 += 1;
        return n;
    }
    let n = h.next();
    h.data.insert(n, (d.clone(), 1));
    h.of.insert(d.clone(), n);
    n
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
pub fn held(s: &Slot) -> [i32; 4] {
    s.as_ref().map_or([-1, 0, 0, 0], |s: &Stack| [s.id as i32, s.count as i32, s.damage as i32, give(&s.data)])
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
        let (a, b) = (give(&named("句柄甲")), give(&named("句柄乙")));
        assert_eq!(a, give(&named("句柄甲")));
        assert!(a > 0 && b > 0 && a != b);
        assert_eq!(data(a), Ok(named("句柄甲")));
        assert_eq!((give(&Data::default()), data(0)), (0, Ok(Data::default())));
        assert!(data(-1).is_err() && data(i32::MAX).is_err());
    }

    #[test]
    fn handle_lives_until_every_give_is_returned() {
        let n = give(&named("句柄丙"));
        assert_eq!((give(&named("句柄丙")), give(&named("句柄丙"))), (n, n));
        // Java 收过两次就不用了，第三次还在路上
        assert_eq!(take_back(n, 2), Ok(()));
        assert_eq!(data(n), Ok(named("句柄丙")));
        assert_eq!(take_back(n, 1), Ok(()));
        assert!(data(n).is_err());
        assert!(take_back(n, 1).is_err());
        assert_ne!(give(&named("句柄丙")), n, "号码不重用");
    }

    #[test]
    fn returning_too_often_is_reported() {
        let n = give(&named("句柄丁"));
        assert!(take_back(n, 2).unwrap_err().contains("多还了 1 次"));
        assert!(data(n).is_err());
    }
}
