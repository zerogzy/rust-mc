//! 待上传显卡的地形改动（openspec 变更 render-thread，design.md D2、D3）。
//!
//! 逻辑这边攒着还没发走的，渲染线程那边攒着发来了还没传完的，两边是同一个类型：发一帧就把整份交过去，用
//! [`Uploads::merge`] 接到后面。同一个区段新的顶掉旧的；改方块产生的插到队首，下一次就传。

use gfx::{LightColumn, TerrainMesh};
use std::collections::{HashSet, VecDeque};

pub type Key = [i32; 4];

#[derive(Default)]
pub struct Uploads {
    pub removals: Vec<Key>,
    pub meshes: VecDeque<TerrainMesh>,
    pub lights: VecDeque<LightColumn>,
    /// `meshes`、`lights` 队首有几个是插队的：接到别的后面时照样排最前。
    front: (usize, usize),
}

impl Uploads {
    pub fn is_empty(&self) -> bool {
        self.removals.is_empty() && self.meshes.is_empty() && self.lights.is_empty()
    }

    /// 这些区段还没传的网格不要了。
    fn drop_meshes(&mut self, gone: &HashSet<Key>) {
        if gone.is_empty() {
            return;
        }
        self.front.0 -= self.meshes.iter().take(self.front.0).filter(|m| gone.contains(&m.key)).count();
        self.meshes.retain(|m| !gone.contains(&m.key));
    }

    fn drop_lights(&mut self, gone: &HashSet<[i32; 2]>) {
        if gone.is_empty() {
            return;
        }
        self.front.1 -= self.lights.iter().take(self.front.1).filter(|l| gone.contains(&l.col)).count();
        self.lights.retain(|l| !gone.contains(&l.col));
    }

    /// 排到队尾。`removed` 从画面里拿掉；`incoming` 里同一个区段有几个的只留最后一个。
    pub fn push(&mut self, removed: Vec<Key>, incoming: Vec<TerrainMesh>) {
        if removed.is_empty() && incoming.is_empty() {
            return;
        }
        let gone = removed.iter().copied().chain(incoming.iter().map(|m| m.key)).collect();
        self.drop_meshes(&gone);
        self.removals.extend(removed);
        self.meshes.extend(last_of_each(incoming));
    }

    /// 改方块产生的：插到队首，本帧就传。
    pub fn push_front(&mut self, removed: Vec<Key>, meshes: Vec<TerrainMesh>, lights: Vec<LightColumn>) {
        self.drop_meshes(&removed.iter().copied().chain(meshes.iter().map(|m| m.key)).collect());
        self.drop_lights(&lights.iter().map(|l| l.col).collect());
        self.removals.extend(removed);
        self.front = (self.front.0 + meshes.len(), self.front.1 + lights.len());
        meshes.into_iter().rev().for_each(|m| self.meshes.push_front(m));
        lights.into_iter().rev().for_each(|l| self.lights.push_front(l));
    }

    pub fn clear_lights(&mut self) {
        self.lights.clear();
        self.front.1 = 0;
    }

    /// 地形的网格全部重做：没传的网格和删除都不要了，光照留着。
    pub fn clear_terrain(&mut self) {
        self.meshes.clear();
        self.removals.clear();
        self.front.0 = 0;
    }

    /// 后来的一份接到后面，插队的仍然排最前。`newer` 里的删除和网格都比这边的新。
    pub fn merge(&mut self, newer: Uploads) {
        let Uploads { removals, mut meshes, mut lights, front } = newer;
        self.drop_meshes(&removals.iter().copied().chain(meshes.iter().map(|m| m.key)).collect());
        self.drop_lights(&lights.iter().map(|l| l.col).collect());
        self.removals.extend(removals);
        let (m, l) = (meshes.split_off(front.0), lights.split_off(front.1));
        meshes.into_iter().rev().for_each(|m| self.meshes.push_front(m));
        lights.into_iter().rev().for_each(|l| self.lights.push_front(l));
        self.front = (self.front.0 + front.0, self.front.1 + front.1);
        self.meshes.extend(m);
        self.lights.extend(l);
    }

    /// 渲染器从队首取走了一些：`front` 跟着减。`before` 是取之前两条队各有几个。
    pub fn taken(&mut self, before: (usize, usize)) {
        self.front.0 = self.front.0.saturating_sub(before.0 - self.meshes.len());
        self.front.1 = self.front.1.saturating_sub(before.1 - self.lights.len());
    }

    /// 还没传的地形网格（不算船的）的 (级, x, z)。
    pub fn waiting(&self) -> impl Iterator<Item = (u32, i32, i32)> + '_ {
        self.meshes.iter().filter(|m| m.body == 0).map(|m| (m.key[0] as u32, m.key[1], m.key[3]))
    }
}

fn last_of_each(incoming: Vec<TerrainMesh>) -> impl Iterator<Item = TerrainMesh> {
    let last: std::collections::HashMap<Key, usize> = incoming.iter().enumerate().map(|(i, m)| (m.key, i)).collect();
    incoming.into_iter().enumerate().filter(move |(i, m)| last[&m.key] == *i).map(|(_, m)| m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    struct Dark;
    impl gfx::lightvol::LightSource for Dark {
        fn row(&self, _: usize, _: i32, _: &mut [u16]) {}
    }

    /// `tag` 记在 scale 里，认得出是哪一份。
    fn mesh(x: i32, tag: u32) -> TerrainMesh {
        TerrainMesh { key: [0, x, 0, 0], origin: [0; 3], scale: tag, faces: Vec::new(), counts: Default::default(), body: 0, light: None }
    }

    fn light(x: i32, window: i32) -> LightColumn {
        LightColumn { col: [x, 0], window, source: Arc::new(Dark) }
    }

    fn meshes(u: &Uploads) -> Vec<(i32, u32)> {
        u.meshes.iter().map(|m| (m.key[1], m.scale)).collect()
    }

    fn lights(u: &Uploads) -> Vec<(i32, i32)> {
        u.lights.iter().map(|l| (l.col[0], l.window)).collect()
    }

    // render-thread / 帧包不丢、不积压 / 增量都传到：接到没传完的后面，同一区段新的顶掉旧的
    #[test]
    fn 新的顶掉没传完的() {
        let mut held = Uploads::default();
        held.push(vec![[0, 9, 0, 0]], vec![mesh(1, 1), mesh(2, 1), mesh(3, 1)]);
        held.lights.extend([light(1, 0), light(2, 0)]);
        let mut newer = Uploads::default();
        newer.push(vec![[0, 3, 0, 0]], vec![mesh(1, 2), mesh(4, 2), mesh(4, 3)]);
        newer.lights.push_back(light(1, 64));
        held.merge(newer);
        assert_eq!(held.removals, [[0, 9, 0, 0], [0, 3, 0, 0]]);
        assert_eq!(meshes(&held), [(2, 1), (1, 2), (4, 3)]);
        assert_eq!(lights(&held), [(2, 0), (1, 64)]);
    }

    // render-thread / 帧包不丢、不积压 / 增量都传到：改方块的排最前，接过去以后也是
    #[test]
    fn 改方块的插队() {
        let mut held = Uploads::default();
        held.push(Vec::new(), vec![mesh(1, 1), mesh(2, 1)]);
        held.push_front(Vec::new(), vec![mesh(5, 1)], vec![light(5, 0)]);
        let mut newer = Uploads::default();
        newer.push(Vec::new(), vec![mesh(3, 1), mesh(2, 1)]);
        newer.push_front(vec![[0, 1, 0, 0]], vec![mesh(2, 7), mesh(6, 7)], vec![light(6, 0)]);
        assert_eq!(meshes(&newer), [(2, 7), (6, 7), (3, 1)], "同一份里也顶掉排在后面的旧网格");
        held.merge(newer);
        assert_eq!(meshes(&held), [(2, 7), (6, 7), (5, 1), (3, 1)]);
        assert_eq!(lights(&held), [(6, 0), (5, 0)]);
        assert_eq!(held.front, (3, 2));
        // 渲染器取走两个网格、一列光照
        held.meshes.drain(..2);
        held.lights.pop_front();
        held.taken((4, 2));
        assert_eq!(held.front, (1, 1));
        held.push(vec![[0, 5, 0, 0]], Vec::new());
        assert_eq!(held.front, (0, 1), "插队的被删了");
    }
}
