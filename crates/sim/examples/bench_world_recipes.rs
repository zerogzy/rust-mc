//! 单个世界包：完整命令重载、首位玩家同步编码、后续玩家共用的正文长度。用 release 单独运行。

use modtest::commandhost::CommandGame;
use std::time::Instant;

fn main() {
    let mut game = CommandGame::new();
    game.write_pack("rmc-test-world-recipes", "data/test/recipe/pair.json",
        r#"{"type":"minecraft:crafting_shaped","pattern":["DD"],"key":{"D":"minecraft:dirt"},"result":{"id":"minecraft:stone"}}"#);
    game.reload();
    let mut reload = Vec::new();
    let mut encode = Vec::new();
    for _ in 0..7 {
        let start = Instant::now();
        game.reload();
        let elapsed = start.elapsed();
        let table = game.commands.world_rules();
        let start = Instant::now();
        let bytes = table.recipe_bytes().expect("同步表超过上限");
        let first = start.elapsed();
        assert!(std::ptr::eq(bytes, table.recipe_bytes().unwrap()));
        assert!(table.book.iter().any(|r| r.w == 2 && r.h == 1 && r.out.name() == "stone"
            && r.key.iter().all(|cell| cell.len() == 1 && sim::item::name(cell[0]) == "dirt")));
        reload.push(elapsed);
        encode.push(first);
        println!("重载 {elapsed:?}，编码 {first:?}，正文 {} 字节", bytes.len());
    }
    reload.sort_unstable();
    encode.sort_unstable();
    println!("中位数：重载 {:?}，编码 {:?}", reload[3], encode[3]);
}
