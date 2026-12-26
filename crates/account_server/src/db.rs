//! 存储。每张表是"编号 → 一行 JSON"，启动时全部读进内存，查询都在内存里做。
//! 改动在一把写锁里进行，记下改过的行；写进 `redb` 的一个事务里、落盘成功以后才算数，
//! 中途出错（业务拒绝、写盘失败、panic）就把内存退回改之前的样子。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{PoisonError, RwLock, RwLockWriteGuard};

use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::StartError;
use crate::model::*;
use crate::site::Refusal;

/// 一行。`keys` 是能按它查的东西，同一个键可以对应几行。
pub trait Row: Clone + Serialize + DeserializeOwned + Send + Sync + 'static {
    const TABLE: &'static str;
    type Key: Ord + Clone + Send + Sync;

    fn set_id(&mut self, id: u64);
    fn keys(&self) -> Vec<Self::Key>;
}

pub struct Table<T: Row> {
    rows: BTreeMap<u64, T>,
    index: BTreeMap<T::Key, BTreeSet<u64>>,
    /// 下一个编号。单独存：删掉最后一行以后编号也不能再用，不然旧的引用会指到新的行上。
    next: u64,
    undo: Vec<(u64, Option<T>)>,
    undo_next: u64,
}

impl<T: Row> Default for Table<T> {
    fn default() -> Self {
        Table { rows: BTreeMap::new(), index: BTreeMap::new(), next: 1, undo: Vec::new(), undo_next: 1 }
    }
}

impl<T: Row> Table<T> {
    pub fn get(&self, id: u64) -> Option<&T> {
        self.rows.get(&id)
    }

    /// 按编号从小到大。
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &T> {
        self.rows.values()
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn find<'a>(&'a self, key: &T::Key) -> impl Iterator<Item = &'a T> + use<'a, T> {
        self.index.get(key).into_iter().flatten().map(|id| &self.rows[id])
    }

    pub fn one(&self, key: &T::Key) -> Option<&T> {
        self.find(key).next()
    }

    /// 编号由表给。
    pub fn insert(&mut self, mut row: T) -> u64 {
        let id = self.next;
        self.next += 1;
        row.set_id(id);
        self.put(id, Some(row));
        id
    }

    /// 改一行。没有这一行返回 `false`。
    pub fn update(&mut self, id: u64, change: impl FnOnce(&mut T)) -> bool {
        let Some(mut row) = self.rows.get(&id).cloned() else { return false };
        change(&mut row);
        row.set_id(id);
        self.put(id, Some(row));
        true
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let had = self.rows.contains_key(&id);
        if had {
            self.put(id, None);
        }
        had
    }

    fn put(&mut self, id: u64, row: Option<T>) {
        let old = self.set(id, row);
        self.undo.push((id, old));
    }

    fn set(&mut self, id: u64, row: Option<T>) -> Option<T> {
        let old = self.rows.remove(&id);
        for key in old.iter().flat_map(Row::keys) {
            if let Some(ids) = self.index.get_mut(&key) {
                ids.remove(&id);
                if ids.is_empty() {
                    self.index.remove(&key);
                }
            }
        }
        if let Some(row) = row {
            for key in row.keys() {
                self.index.entry(key).or_default().insert(id);
            }
            self.rows.insert(id, row);
        }
        old
    }
}

/// 存盘那一侧看到的表，不管行是什么类型。
trait AnyTable {
    fn name(&self) -> &'static str;
    fn load(&mut self, id: u64, bytes: &[u8]) -> Result<(), serde_json::Error>;
    fn next(&self) -> u64;
    fn set_next(&mut self, next: u64);
    fn dirty(&self) -> bool;
    fn changed(&self) -> Vec<(u64, Option<Vec<u8>>)>;
    fn keep(&mut self);
    fn roll_back(&mut self);
}

impl<T: Row> AnyTable for Table<T> {
    fn name(&self) -> &'static str {
        T::TABLE
    }

    fn load(&mut self, id: u64, bytes: &[u8]) -> Result<(), serde_json::Error> {
        let mut row: T = serde_json::from_slice(bytes)?;
        row.set_id(id);
        self.set(id, Some(row));
        Ok(())
    }

    fn next(&self) -> u64 {
        self.next
    }

    fn set_next(&mut self, next: u64) {
        self.next = next;
        self.undo_next = next;
    }

    fn dirty(&self) -> bool {
        !self.undo.is_empty()
    }

    fn changed(&self) -> Vec<(u64, Option<Vec<u8>>)> {
        let ids: BTreeSet<u64> = self.undo.iter().map(|(id, _)| *id).collect();
        let encode = |row: &T| serde_json::to_vec(row).expect("行都是普通的结构，编得成 JSON");
        ids.into_iter().map(|id| (id, self.rows.get(&id).map(encode))).collect()
    }

    fn keep(&mut self) {
        self.undo.clear();
        self.undo_next = self.next;
    }

    fn roll_back(&mut self) {
        while let Some((id, old)) = self.undo.pop() {
            self.set(id, old);
        }
        self.next = self.undo_next;
    }
}

/// 全部数据。
#[derive(Default)]
pub struct Data {
    pub users: Table<User>,
    pub players: Table<Player>,
    pub textures: Table<Texture>,
    pub closet: Table<ClosetItem>,
    pub tokens: Table<Token>,
    pub options: Table<OptionRow>,
    pub sessions: Table<WebSession>,
    pub reports: Table<Report>,
    pub notices: Table<Notice>,
    pub lines: Table<LangLine>,
    pub ygg_log: Table<YggLog>,
    pub oauth_clients: Table<OauthClient>,
    pub oauth_tokens: Table<OauthToken>,
}

impl Data {
    /// 新加的表在旧的数据文件里没有，打开时当空表。
    fn tables(&mut self) -> [&mut dyn AnyTable; 13] {
        [
            &mut self.users,
            &mut self.players,
            &mut self.textures,
            &mut self.closet,
            &mut self.tokens,
            &mut self.options,
            &mut self.sessions,
            &mut self.reports,
            &mut self.notices,
            &mut self.lines,
            &mut self.ygg_log,
            &mut self.oauth_clients,
            &mut self.oauth_tokens,
        ]
    }
}

const NEXT: TableDefinition<&str, u64> = TableDefinition::new("next_id");

fn rows(name: &str) -> TableDefinition<'_, u64, &'static [u8]> {
    TableDefinition::new(name)
}

pub struct Db {
    data: RwLock<Data>,
    file: Database,
}

/// 写到一半退出（出错或 panic）时把内存退回去。
struct Pending<'a> {
    data: RwLockWriteGuard<'a, Data>,
    done: bool,
}

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        if !self.done {
            for t in self.data.tables() {
                t.roll_back();
            }
        }
    }
}

impl Db {
    pub fn open(path: &Path) -> Result<Db, StartError> {
        let bad = |e: String| StartError::new(format!("{} 打不开：{e}", path.display()));
        let file = Database::create(path).map_err(|e| match e {
            redb::DatabaseError::DatabaseAlreadyOpen => StartError::in_use(path),
            e => bad(e.to_string()),
        })?;
        let mut data = Data::default();
        let read = || -> Result<(), redb::Error> {
            let tx = file.begin_read()?;
            for t in data.tables() {
                let table = match tx.open_table(rows(t.name())) {
                    Ok(table) => table,
                    Err(redb::TableError::TableDoesNotExist(_)) => continue,
                    Err(e) => return Err(e.into()),
                };
                let mut last = 0;
                for row in table.iter()? {
                    let (id, bytes) = row?;
                    last = id.value();
                    t.load(last, bytes.value())
                        .map_err(|e| redb::Error::Corrupted(format!("{} 的第 {last} 行：{e}", t.name())))?;
                }
                let next = tx.open_table(NEXT)?.get(t.name())?.map_or(1, |n| n.value());
                t.set_next(next.max(last + 1));
            }
            Ok(())
        };
        let mut read = read;
        read().map_err(|e| bad(e.to_string()))?;
        Ok(Db { data: RwLock::new(data), file })
    }

    pub fn read<R>(&self, look: impl FnOnce(&Data) -> R) -> R {
        // 写的一方 panic 时内存已经退回去了，中毒的锁照用
        look(&self.data.read().unwrap_or_else(PoisonError::into_inner))
    }

    /// 改数据：`change` 返回错误或者写盘失败，就当什么都没发生。
    pub fn write<R>(&self, change: impl FnOnce(&mut Data) -> Result<R, Refusal>) -> Result<R, Refusal> {
        let data = self.data.write().unwrap_or_else(PoisonError::into_inner);
        let mut pending = Pending { data, done: false };
        let out = change(&mut pending.data)?;
        self.save(&mut pending.data).map_err(|e| Refusal::storage(&e))?;
        for t in pending.data.tables() {
            t.keep();
        }
        pending.done = true;
        Ok(out)
    }

    fn save(&self, data: &mut Data) -> Result<(), redb::Error> {
        if !data.tables().iter().any(|t| t.dirty()) {
            return Ok(());
        }
        let tx = self.file.begin_write()?;
        {
            let mut next = tx.open_table(NEXT)?;
            for t in data.tables().iter().filter(|t| t.dirty()) {
                let mut table = tx.open_table(rows(t.name()))?;
                for (id, row) in t.changed() {
                    match row {
                        Some(bytes) => table.insert(id, bytes.as_slice())?,
                        None => table.remove(id)?,
                    };
                }
                next.insert(t.name(), t.next())?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::site::testing::TempDir;

    fn user(email: &str) -> User {
        User { email: email.into(), ..User::default() }
    }

    #[test]
    fn refused_change_leaves_nothing() {
        let dir = TempDir::new();
        let db = Db::open(&dir.path().join("a.redb")).unwrap();
        db.write(|d| Ok(d.users.insert(user("a@x")))).unwrap();
        let out = db.write(|d| {
            d.users.update(1, |u| u.email = "b@x".into());
            d.users.insert(user("c@x"));
            d.users.remove(1);
            Err::<(), _>(Refusal::new("auth.validation.user"))
        });
        assert!(out.is_err());
        db.read(|d| {
            assert_eq!(d.users.len(), 1);
            assert_eq!(d.users.one(&UserKey::Email("a@x".into())).unwrap().id, 1);
            assert!(d.users.one(&UserKey::Email("b@x".into())).is_none());
            assert!(d.users.one(&UserKey::Email("c@x".into())).is_none());
        });
        // 退回以后编号也不跳
        assert_eq!(db.write(|d| Ok(d.users.insert(user("d@x")))).unwrap(), 2);
    }

    #[test]
    fn panic_rolls_back() {
        let dir = TempDir::new();
        let db = Db::open(&dir.path().join("a.redb")).unwrap();
        let hit = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = db.write::<()>(|d| {
                d.users.insert(user("a@x"));
                panic!("测试用的 panic");
            });
        }));
        assert!(hit.is_err());
        assert_eq!(db.read(|d| d.users.len()), 0);
        db.write(|d| Ok(d.users.insert(user("b@x")))).unwrap();
        assert_eq!(db.read(|d| d.users.len()), 1);
    }

    #[test]
    fn reopened_file_has_the_same_rows_and_never_reuses_ids() {
        let dir = TempDir::new();
        let path = dir.path().join("a.redb");
        {
            let db = Db::open(&path).unwrap();
            db.write(|d| {
                d.users.insert(user("a@x"));
                d.users.insert(user("b@x"));
                Ok(())
            })
            .unwrap();
            db.write(|d| Ok(d.users.remove(2))).unwrap();
        }
        let db = Db::open(&path).unwrap();
        assert_eq!(db.read(|d| d.users.iter().map(|u| u.email.clone()).collect::<Vec<_>>()), ["a@x"]);
        assert_eq!(db.write(|d| Ok(d.users.insert(user("c@x")))).unwrap(), 3);
    }

    #[test]
    fn second_open_says_in_use() {
        let dir = TempDir::new();
        let path = dir.path().join("a.redb");
        let _db = Db::open(&path).unwrap();
        assert!(Db::open(&path).err().unwrap().is_in_use());
    }
}
