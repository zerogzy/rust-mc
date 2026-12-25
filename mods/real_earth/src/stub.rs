//! 测试替身：地面和气候到处一样的平地，不联网，其余走真实地球的代码（openspec 变更 mod-worldgen design.md D8、earth-mod design.md D10）。

use crate::planet::Planet;
use earth::{Earth, Params};
use modapi::BlockId;
use modapi::generator::{DimensionType, Generated, Ground, LevelStem, Table, Terrain};
use modapi::serde_json::json;
use std::cell::RefCell;
use std::sync::Arc;

/// 每一格都是 `ground`，柯本气候代号都是 `code`。
#[derive(Clone, Copy, Debug)]
pub struct Stub {
    pub ground: Ground,
    pub code: &'static str,
}

impl Stub {
    /// 地面在 `top`（最高的实心方块的 y）、表层是 `id`、没有水和植被的平地。
    pub fn flat(top: i32, id: BlockId, code: &'static str) -> Self {
        Self { ground: Ground { top, id, fill: modapi::generator::STONE, water: -1, cover: 0, sea: false }, code }
    }
}

thread_local! {
    static STUB: RefCell<Option<(Stub, Option<Arc<Table>>)>> = const { RefCell::new(None) };
}

/// 本线程之后经注册表造的真实地球都换成这个平地和地物表（None = 没装带地物的模组）。
pub fn set(stub: Stub, table: Option<Arc<Table>>) {
    STUB.set(Some((stub, table)));
}

/// [`set`] 过的。
pub(crate) fn current() -> Option<(Stub, Option<Arc<Table>>)> {
    STUB.with_borrow(Clone::clone)
}

/// 直接造这个平地的地形，带给定的地物表和“哪些列已经生成过”。
pub fn terrain(stub: Stub, table: Option<Arc<Table>>, generated: &Generated) -> Terrain {
    // 只用它的参数（矿的种子、比例），不会去下载
    let p = Params { lat: 30.0, lon: 100.0, scale: 1.0 };
    let stem = LevelStem { dimension: DimensionType::tall(), generator: crate::id(), settings: json!({ "lat": p.lat, "lon": p.lon, "scale": p.scale }) };
    Terrain::new(crate::id(), stem, Box::new(Planet::new(Earth::new(p), Default::default(), table, generated, Some(stub))))
}
