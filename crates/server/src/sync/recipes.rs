//! 同步菜单用的配方。换表后等玩家确认，旧界面的操作不能用到新的下标。

use protocol::game::inventory::{ClientboundRecipes, RECIPE_PART};
use protocol::{Component, ConnectionHandle};
use sim::rules::{WorldRules, sync::MAX_BYTES};

#[derive(Default)]
pub struct Seen {
    sent: Option<WorldRules>,
    revision: u32,
    confirmed: u32,
}

impl Seen {
    pub fn revision(&self) -> u32 {
        self.revision
    }

    pub fn changed(&self, now: &WorldRules) -> bool {
        self.sent.as_ref().is_none_or(|r| !r.same(now))
    }

    pub fn send(&mut self, now: &WorldRules, to: &ConnectionHandle) {
        if !self.changed(now) {
            return;
        }
        let Some(data) = now.encode_recipes() else {
            to.disconnect(Component::literal("配方表超过同步上限"));
            return;
        };
        self.sent = Some(now.clone());
        self.revision += 1;
        // 初次进服且没有世界覆盖时，已有的基础表下标可直接使用。
        if self.revision == 1 && now.same(&WorldRules::default()) {
            self.confirmed = 1;
        }
        for (i, part) in data.chunks(RECIPE_PART).enumerate() {
            let _ = to.send(ClientboundRecipes {
                revision: self.revision, offset: (i * RECIPE_PART) as u32,
                total: data.len() as u32, data: part.to_vec().into(),
            });
        }
    }

    pub fn confirm(&mut self, revision: u32) {
        if self.revision == revision {
            self.confirmed = revision;
        }
    }

    pub fn current(&self, now: &WorldRules) -> bool {
        self.confirmed == self.revision && self.sent.as_ref().unwrap_or(&WorldRules::default()).same(now)
    }
}

/// 连接私有的收包进度。包有序，缺片、乱序、重复或半途更换版本都是坏包。
#[derive(Default)]
pub struct Receiving {
    pub revision: u32,
    pub acknowledged: u32,
    total: usize,
    data: Vec<u8>,
}

impl Receiving {
    pub fn part(&mut self, p: &ClientboundRecipes) -> Result<Option<WorldRules>, String> {
        let total = p.total as usize;
        if self.revision.checked_add(1) != Some(p.revision) || p.offset as usize != self.data.len()
            || total > MAX_BYTES || total <= self.data.len() || self.total != 0 && self.total != total
            || p.data.len() != RECIPE_PART.min(total - self.data.len()) {
            return Err("服务端配方分片错误".into());
        }
        self.total = total;
        self.data.extend_from_slice(&p.data);
        if self.data.len() != total { return Ok(None) }
        let table = WorldRules::decode_recipes(&self.data).ok_or("服务端配方表错误")?;
        self.revision = p.revision;
        self.data = Vec::new();
        self.total = 0;
        Ok(Some(table))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_and_late() {
        let mut rx = Receiving::default();
        let data = WorldRules::default().encode_recipes().unwrap();
        let mut packets: Vec<_> = data.chunks(RECIPE_PART).enumerate().map(|(i, part)| ClientboundRecipes {
            revision: 1, offset: (i * RECIPE_PART) as u32, total: data.len() as u32, data: part.to_vec().into(),
        }).collect();
        let end = packets.pop().unwrap();
        let mut bad = end.clone();
        bad.total = MAX_BYTES as u32 + 1;
        assert!(rx.part(&bad).is_err());
        for p in &packets {
            assert!(rx.part(p).unwrap().is_none());
            assert_eq!(rx.revision, 0);
            assert!(rx.part(p).is_err());
        }
        assert!(rx.part(&end).unwrap().is_some());
        assert!(rx.part(&end).is_err());
        let mut sent = Seen { revision: 2, confirmed: 1, sent: Some(Default::default()) };
        sent.confirm(1);
        assert!(!sent.current(&WorldRules::default()));
        sent.confirm(2);
        assert!(sent.current(&WorldRules::default()));
    }
}
