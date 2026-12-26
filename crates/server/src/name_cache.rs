//! 名字对应哪个玩家，存在 `usercache.json`。照 `CachedUserNameToIdResolver`；缓存里没有时去哪里查由调用方定。

use std::path::PathBuf;

use protocol::GameProfile;

use crate::lists::{Date, parse_objects, profile_from_json, profile_to_json, text, to_pretty_json, write_file};

/// 照 `GAMEPROFILES_MRU_LIMIT`。
const MAX_ENTRIES: usize = 1000;

struct Entry {
    profile: GameProfile,
    expires: Date,
}

pub struct NameCache {
    path: PathBuf,
    /// 最近用过的在前。
    entries: Vec<Entry>,
}

impl NameCache {
    /// 没有文件、读不懂都当成空的：丢了只是要重新查一次。
    pub fn load(path: PathBuf) -> NameCache {
        let objects = std::fs::read(&path).ok().and_then(|b| parse_objects(&String::from_utf8_lossy(&b)).ok()).unwrap_or_default();
        let mut cache = NameCache { path, entries: Vec::new() };
        for o in objects.iter().rev() {
            if let (Some(profile), Some(expires)) = (profile_from_json(o), text(o, "expiresOn").and_then(|s| Date::parse(&s))) {
                cache.put(profile, expires);
            }
        }
        cache
    }

    /// 不分大小写；过期的当成没有。
    pub fn get(&mut self, name: &str) -> Option<GameProfile> {
        let i = self.entries.iter().position(|e| e.profile.name.eq_ignore_ascii_case(name))?;
        let entry = self.entries.remove(i);
        if entry.expires <= Date::now() {
            self.save();
            return None;
        }
        let profile = entry.profile.clone();
        self.entries.insert(0, entry);
        Some(profile)
    }

    /// 记一个月，当场存盘。
    pub fn add(&mut self, profile: &GameProfile) {
        self.put(GameProfile { properties: Vec::new(), ..profile.clone() }, Date::now().plus_a_month());
        self.save();
    }

    /// 存不了时返回假。
    pub fn save(&self) -> bool {
        let objects: Vec<_> = self
            .entries
            .iter()
            .map(|e| {
                let mut o = profile_to_json(&e.profile);
                o.insert("expiresOn".into(), e.expires.format().into());
                o
            })
            .collect();
        write_file(&self.path, &to_pretty_json(&objects)).is_ok()
    }

    /// 同名的、同一个人的旧名字都换掉。
    fn put(&mut self, profile: GameProfile, expires: Date) {
        self.entries.retain(|e| e.profile.id != profile.id && !e.profile.name.eq_ignore_ascii_case(&profile.name));
        self.entries.insert(0, Entry { profile, expires });
        self.entries.truncate(MAX_ENTRIES);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lists::TestDir;

    #[test]
    fn remembers_across_restarts_and_replaces_old_names() {
        let dir = TestDir::new();
        let open = || NameCache::load(dir.path("usercache.json"));
        let (alice, bob) = (GameProfile::offline("Alice"), GameProfile::offline("Bob"));
        let mut cache = open();
        cache.add(&alice);
        cache.add(&bob);
        assert_eq!(open().get("ALICE"), Some(alice.clone()));
        // 改了名：旧名字查不到
        cache.add(&GameProfile { name: "Alicia".into(), ..alice.clone() });
        assert_eq!((open().get("alice"), open().get("alicia").map(|p| p.id)), (None, Some(alice.id)));
        // 名字给了别人
        cache.add(&GameProfile { name: "bob".into(), ..alice.clone() });
        assert_eq!(open().get("Bob").map(|p| p.id), Some(alice.id));
        assert_eq!(open().entries.len(), 1);
    }

    #[test]
    fn expired_and_broken_entries_are_dropped() {
        let dir = TestDir::new();
        let path = dir.path("usercache.json");
        let id = GameProfile::offline("Alice").id;
        let write = |date: &str| std::fs::write(&path, format!(r#"[{{"name":"Alice","uuid":"{id}","expiresOn":"{date}"}}]"#)).unwrap();
        write("2999-01-01 00:00:00 +0800");
        assert!(NameCache::load(path.clone()).get("Alice").is_some());
        write("2001-01-01 00:00:00 +0800");
        assert!(NameCache::load(path.clone()).get("Alice").is_none());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "[]");
        std::fs::write(&path, "{坏的").unwrap();
        assert!(NameCache::load(path).get("Alice").is_none());
    }
}
