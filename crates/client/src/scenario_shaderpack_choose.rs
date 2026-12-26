//! 选光影包的场景（openspec shaderpack-pipeline：「选光影包」和「编译不卡住画面」里不用显卡的部分）。
//! 换上以后的画面由视图 `shaderpack:test` 断言。

use super::*;
use std::io::Write;

struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp(name: &str) -> Dir {
    let d = std::env::temp_dir().join(format!("rmc-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    Dir(d)
}

fn zip_with(path: &Path, entry: &str) {
    let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    z.start_file(entry, zip::write::SimpleFileOptions::default()).unwrap();
    z.write_all(b"void main() {}").unwrap();
    z.finish().unwrap();
}

#[test]
fn 列出包() {
    let d = temp("packs-list");
    std::fs::create_dir_all(d.0.join("乙包/shaders")).unwrap();
    zip_with(&d.0.join("a包.zip"), "shaders/final.fsh");
    std::fs::create_dir_all(d.0.join("别的/textures")).unwrap();
    zip_with(&d.0.join("b材质.zip"), "assets/minecraft/x.png");
    std::fs::write(d.0.join("a包.zip.txt"), "A=1").unwrap();
    assert_eq!(list_in(&d.0), ["a包.zip", "乙包"]);
    assert!(list_in(&d.0.join("没有这个目录")).is_empty());
}

#[test]
fn 命令行选的包不存在() {
    let d = temp("packs-missing");
    let e = load(&d.0, "没有的包", "", false, [64, 64], true).err().expect("没有的包还读出来了");
    assert!(e.contains("找不到") && e.contains("没有的包"), "{e}");
}

#[test]
fn 坏包() {
    let d = temp("packs-broken");
    let shaders = d.0.join("坏的/shaders");
    std::fs::create_dir_all(&shaders).unwrap();
    std::fs::write(shaders.join("final.vsh"), "#version 330 compatibility\nvoid main() { gl_Position = ftransform(); }\n").unwrap();
    std::fs::write(shaders.join("final.fsh"), "#version 330 compatibility\nvoid main() { gl_FragData[0] = vec4(没写完; }\n").unwrap();
    let e = load(&d.0, "坏的", "", false, [64, 64], true).err().expect("final 有语法错误还能用");
    assert!(e.contains("final") && e.len() > "final".len() + 4, "要写明是 final 和错误的内容：{e}");
}

#[test]
fn 手里的东西() {
    let held = |old| Held { items: BTreeMap::from([("minecraft:torch".into(), 50)]), old };
    let hands = [Some(("stone", 0)), Some(("torch", 14))];
    assert_eq!(held(true).values(hands), [(-1, 14), (50, 14)], "默认副手更亮时主手也按它算");
    assert_eq!(held(false).values(hands), [(-1, 0), (50, 14)]);
    assert_eq!(held(true).values([None, None]), [(-1, 0), (-1, 0)]);
}

/// 不是方块的物品（钻石）不发光；以前拿它当方块编号去查，一拿在手里就崩。
#[test]
fn 手里东西的亮度() {
    let r = world::reg();
    let light = |name: &str| light_of(r.item(name).unwrap_or_else(|| panic!("前提：有物品 {name}")));
    assert_eq!(["minecraft:diamond", "minecraft:stone", "minecraft:torch"].map(light), [0, 0, 14]);
    assert!(r.item("minecraft:diamond") >= Some(world::blocks::ITEM_BASE), "前提：钻石不是方块");
}

/// 场景：方块编号照 block.properties。着色器把 [`NONE`] 读成 -1（`pull.glsl` 写 `in_mc_Entity` 的地方）。
#[test]
fn 方块编号照_block_properties() {
    let program = "#version 330 compatibility\nvoid main() {}\n";
    let files = [("block.properties", "block.10001=grass_block\nblock.10002=water\n"), ("final.vsh", program), ("final.fsh", program)];
    let pack = Pack::load(&Source::from_files("编号", files), &BTreeMap::new(), &Env::default()).unwrap();
    let (ids, _) = block_ids(&pack);
    let r = world::blocks::reg();
    let of = |name: &str| -> Vec<u32> {
        let Look::Cube(c) = world::visual::visuals().look(r.default_of(name).unwrap()) else { panic!("前提：{name} 是整格方块") };
        c.list.iter().flat_map(|x| x.1).map(|m| ids.materials[m as usize] & 0xffff).collect()
    };
    assert!(!of("grass_block").is_empty());
    assert!(of("grass_block").iter().all(|id| *id == 10001), "草方块：{:?}", of("grass_block"));
    assert!(of("stone").iter().all(|id| *id == NONE), "没写到的：{:?}", of("stone"));
    assert_eq!(ids.water & 0xffff, 10002);
}

/// 规格 shaderpack-distant「材质编号」。
#[test]
fn 远景的材质编号() {
    let r = world::blocks::reg();
    let want = [("grass_block", 13), ("oak_leaves", 1), ("stone", 2), ("sand", 9), ("snow_block", 8), ("water", 12), ("lava", 6), ("oak_log", 3), ("dirt", 5), ("deepslate", 7)];
    for (name, id) in want {
        let s = r.default_of(name).unwrap_or_else(|| panic!("没有 {name}"));
        assert_eq!(distant_material(s), id, "{name}");
    }
    // 写进材质表的位置，泥土和草方块共用底面的材质
    let source = Source::from_files("空", [("final.fsh", b"void main() {}".to_vec())]);
    let pack = Pack::load(&source, &BTreeMap::new(), &Env::default()).unwrap_or_else(|e| panic!("{}", e.0));
    let (ids, _) = block_ids(&pack);
    let v = world::visual::visuals();
    for (name, id) in [("stone", 2), ("dirt", 5), ("sand", 9)] {
        let Look::Cube(c) = v.look(r.default_of(name).unwrap()) else { panic!("{name} 不是整格的") };
        assert_eq!(ids.materials[c.list[0].1[2] as usize] >> 20 & 15, id, "{name}");
    }
    assert_eq!(ids.materials[v.far_water as usize] >> 20 & 15, 12);
}
