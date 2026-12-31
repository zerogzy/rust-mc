//! 物品带的数据过桥时的句柄（openspec 变更 item-data-ownership，design.md D6）。
//!
//! Java 那边只存一个数、只跟着搬；内容相同的数据是同一个句柄，所以 Java 比两个数就是比内容。0 是没有数据。

use sim::item::{Data, Slot, Stack};
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Default)]
struct Handles {
    /// 第 n 个是句柄 n + 1。
    data: Vec<Data>,
    of: HashMap<Data, i32>,
}

static HANDLES: Mutex<Option<Handles>> = Mutex::new(None);

pub fn of(d: &Data) -> i32 {
    if d.is_none() {
        return 0;
    }
    let mut h = HANDLES.lock().unwrap_or_else(|e| e.into_inner());
    let h = h.get_or_insert_default();
    if let Some(&n) = h.of.get(d) {
        return n;
    }
    h.data.push(d.clone());
    let n = h.data.len() as i32;
    h.of.insert(d.clone(), n);
    n
}

pub fn data(n: i32) -> Result<Data, String> {
    if n == 0 {
        return Ok(Data::default());
    }
    let h = HANDLES.lock().unwrap_or_else(|e| e.into_inner());
    let at = usize::try_from(n).ok().and_then(|n| n.checked_sub(1));
    at.and_then(|i| h.as_ref()?.data.get(i)).cloned().ok_or_else(|| format!("物品数据的句柄 {n} 不存在"))
}

/// 手里的一叠过桥是四个数：物品编号或 -1、数量、磨损、数据的句柄。
pub fn held(s: &Slot) -> [i32; 4] {
    s.as_ref().map_or([-1, 0, 0, 0], |s: &Stack| [s.id as i32, s.count as i32, s.damage as i32, of(&s.data)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::item::Name;

    #[test]
    fn equal_data_has_one_handle() {
        let named = |t: &str| Stack::new(3, 1).with_title(Name::new(t)).data;
        let (a, b) = (of(&named("句柄甲")), of(&named("句柄乙")));
        assert_eq!(a, of(&named("句柄甲")));
        assert!(a > 0 && b > 0 && a != b);
        assert_eq!(data(a), Ok(named("句柄甲")));
        assert_eq!((of(&Data::default()), data(0)), (0, Ok(Data::default())));
        assert!(data(-1).is_err() && data(i32::MAX).is_err());
    }
}
