//! 生成器的指纹和种子：两端确认算得出一样的地形（openspec 变更 gen-handshake，design.md D1～D3）。
//! 客户端收到以后的那一半在 `client/src/replica/generator.rs`。

use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use protocol::game::chunk::ClientboundLevelGenerator;
use world::generator::{self, ENGINE, by_seed};
use world::terrain_gen::Terrain;

use super::save::{GeneratorData, crc32};

/// 本机生成地形用的东西。
#[derive(Clone, Debug, Default)]
pub struct Here {
    /// 官方 jar。
    pub jar: Option<PathBuf>,
    /// 启用的数据包和模组 jar，照加载的次序。
    pub packs: Vec<world::PackAt>,
    /// 装着的模组。
    pub mods: Vec<String>,
}

/// 包里影响地形的文件：（名字，大小，CRC32）。
type Files = Vec<(String, u64, u32)>;

/// `data/<命名空间>/` 下面，影响地形的几类。
fn matters(name: &str) -> bool {
    let Some((_, rest)) = name.strip_prefix("data/").and_then(|n| n.split_once('/')) else { return false };
    ["worldgen/", "structure/", "neoforge/", "tags/"].iter().any(|d| rest.starts_with(d)) && !rest.starts_with("tags/function/") && !rest.ends_with('/')
}

fn files(pack: &world::PackAt) -> Result<Files, String> {
    let pack = match pack {
        world::PackAt::Path(path) => path,
        world::PackAt::Files(source) => {
            // 来源按文件名排好了，和目录、zip 用同一套筛选和指纹格式。
            let mut out = Files::new();
            for name in source.names().iter().filter(|n| matters(n)) {
                let bytes = source.read(name).ok_or_else(|| format!("{} 的 {name} 读不了", source.name()))?;
                out.push((name.clone(), bytes.len() as u64, crc32(&bytes)));
            }
            return Ok(out);
        }
    };
    let fail = |e: &dyn std::fmt::Display| format!("{} 读不了：{e}", pack.display());
    let mut out = Files::new();
    if pack.is_dir() {
        walk(&pack.join("data"), "data", &mut out).map_err(|e| fail(&e))?;
    } else {
        // zip 的目录里现成有大小和 CRC32，不解压。
        let file = File::open(pack).map_err(|e| fail(&e))?;
        let mut zip = zip::ZipArchive::new(BufReader::new(file)).map_err(|e| fail(&e))?;
        let names: Vec<String> = zip.file_names().filter(|n| matters(n)).map(String::from).collect();
        for name in names {
            let i = zip.index_for_name(&name).expect("刚从里面列出来的");
            let e = zip.by_index_raw(i).map_err(|e| fail(&e))?;
            out.push((name, e.size(), e.crc32()));
        }
    }
    out.sort();
    Ok(out)
}

/// 不跟符号链接；没有这个目录是空的。
fn walk(dir: &Path, prefix: &str, out: &mut Files) -> std::io::Result<()> {
    let entries = match std::fs::read_dir(dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    for entry in entries {
        let entry = entry?;
        let name = format!("{prefix}/{}", entry.file_name().to_string_lossy());
        let ty = entry.file_type()?;
        if ty.is_dir() {
            walk(&entry.path(), &name, out)?;
        } else if ty.is_file() && matters(&name) {
            let bytes = std::fs::read(entry.path())?;
            out.push((name, bytes.len() as u64, crc32(&bytes)));
        }
    }
    Ok(())
}

impl Here {
    /// 生成器的指纹。要读各个包的目录，放在后台算。
    pub fn fingerprint(&self) -> Result<[u8; 16], String> {
        let mut text = format!("engine {ENGINE}\n");
        let jar = self.jar.clone().map(world::PackAt::Path);
        for pack in jar.iter().chain(&self.packs) {
            let files = files(pack)?;
            // 和地形不相干的包，有没有都一样
            if files.is_empty() {
                continue;
            }
            text.push_str("pack\n");
            for (name, size, crc) in files {
                text.push_str(&format!("{size} {crc:08x} {name}\n"));
            }
        }
        for id in &self.mods {
            text.push_str(&format!("mod {id}\n"));
        }
        Ok(levelgen::md5(text.as_bytes()))
    }

    /// 照服务器说的建地形。指纹不同、不是引擎自带的生成器、设置不对时说明原因。慢，放在后台。
    pub fn terrain(&self, g: &ClientboundLevelGenerator) -> Result<Arc<Terrain>, String> {
        if g.fingerprint[..] != self.fingerprint()? {
            return Err("和服务器的游戏版本、官方文件、模组或数据包不一样".into());
        }
        let data: GeneratorData = serde_json::from_str(&g.generator).map_err(|e| format!("生成器的设置看不懂：{e}"))?;
        let id = generator::installed().resolve_generator(data.generator()?);
        // 先看再建：模组的生成器可能一建就去下载
        if !by_seed(id) {
            return Err(format!("生成器 {id} 不能只凭种子算"));
        }
        data.terrain(g.seed, &[], &Default::default(), &self.packs, self.jar.as_deref())
    }
}

/// 一个世界的地形是怎么来的。
#[derive(Clone, Debug)]
pub struct Recipe {
    seed: i64,
    generator: GeneratorData,
    here: Here,
}

impl Recipe {
    /// None = 这个世界不能只凭种子算出来。
    pub fn new(seed: i64, terrain: &Terrain, here: Here) -> Option<Recipe> {
        by_seed(terrain.stem().generator).then(|| Recipe { seed, generator: GeneratorData::new(terrain.preset(), terrain.stem()), here })
    }

    fn packet(&self) -> Result<ClientboundLevelGenerator, String> {
        let generator = serde_json::to_string(&self.generator).map_err(|e| e.to_string())?;
        Ok(ClientboundLevelGenerator { fingerprint: self.here.fingerprint()?.to_vec().into(), seed: self.seed, generator })
    }
}

/// 要发给客户端的：第一次有人要时在后台算指纹。
pub struct Offer {
    recipe: Option<Recipe>,
    made: Arc<OnceLock<Arc<ClientboundLevelGenerator>>>,
}

impl Offer {
    pub fn new(recipe: Recipe) -> Offer {
        Offer { recipe: Some(recipe), made: Arc::default() }
    }

    /// 算好了才有。
    pub fn get(&mut self) -> Option<Arc<ClientboundLevelGenerator>> {
        if let Some(recipe) = self.recipe.take() {
            let made = self.made.clone();
            std::thread::spawn(move || match recipe.packet() {
                Ok(p) => _ = made.set(Arc::new(p)),
                Err(e) => world::log::warn(format!("种子不发给客户端，生成器的指纹算不出来：{e}")),
            });
        }
        self.made.get().cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Dir {
            let dir = std::env::temp_dir().join(format!("rmc-test-recipe-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Dir(dir)
        }

        fn folder(&self, name: &str, files: &[(&str, &str)]) -> PathBuf {
            let root = self.0.join(name);
            for (file, text) in files {
                let p = root.join(file);
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                std::fs::write(p, text).unwrap();
            }
            root
        }

        fn zip(&self, name: &str, files: &[(&str, &str)]) -> PathBuf {
            let path = self.0.join(name);
            let mut z = zip::ZipWriter::new(File::create(&path).unwrap());
            for (file, text) in files {
                z.start_file(*file, zip::write::SimpleFileOptions::default()).unwrap();
                z.write_all(text.as_bytes()).unwrap();
            }
            z.finish().unwrap();
            path
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const HUT: [(&str, &str); 3] = [("pack.mcmeta", "{}"), ("data/ws/structure/hut.nbt", "hut"), ("data/ws/worldgen/structure_set/a/hut.json", "{\"a\": 1}")];
    const FORT: [(&str, &str); 1] = [("data/ws/tags/worldgen/biome/fort.json", "[]")];
    const JAR: [(&str, &str); 2] = [("data/minecraft/worldgen/noise/cave.json", "1"), ("assets/minecraft/a.png", "x")];

    fn print(jar: &Path, packs: &[&PathBuf], mods: &[&str]) -> [u8; 16] {
        let here = Here { jar: Some(jar.to_owned()), packs: packs.iter().map(|p| (*p).clone().into()).collect(), mods: mods.iter().map(|m| m.to_string()).collect() };
        here.fingerprint().unwrap()
    }

    #[test]
    fn generated_matches_directory_and_zip() {
        use modjar::finders::GeneratedPack;
        use world::PackAt;

        let d = Dir::new("generated");
        let folder = PackAt::Path(d.folder("hut", &HUT));
        let zip = PackAt::Path(d.zip("hut.zip", &HUT));
        let generated = |hut: &str| {
            let p = GeneratedPack::new("hut").with(HUT[2].0, HUT[2].1).with(HUT[1].0, hut).with(HUT[0].0, HUT[0].1);
            PackAt::Files(Arc::new(p))
        };
        let memory = generated("hut");
        let changed = generated("hat");
        let fingerprint = |p: &PackAt| Here { packs: vec![p.clone()], ..Here::default() }.fingerprint().unwrap();
        for at in [&folder, &zip, &memory] {
            let pack = modjar::pack::Pack::open_at(at).unwrap();
            for (name, text) in HUT {
                assert_eq!(pack.read(name).unwrap(), text.as_bytes());
            }
            assert_eq!(files(at).unwrap(), files(&folder).unwrap());
            assert_eq!(fingerprint(at), fingerprint(&folder));
        }
        assert_eq!(modjar::pack::Pack::open_at(&changed).unwrap().read(HUT[1].0).unwrap(), b"hat");
        assert_ne!(fingerprint(&memory), fingerprint(&changed));
    }

    // gen-handshake / 生成器指纹 / 同样的东西
    #[test]
    fn 同样的东西() {
        let d = Dir::new("same");
        let jar = d.zip("26.3.jar", &JAR);
        let (folder, zip) = (d.folder("hut", &HUT), d.zip("hut.zip", &HUT));
        let files = |path: &PathBuf| files(&path.clone().into());
        assert_eq!(files(&folder).unwrap().len(), 2, "前提：影响地形的有两个文件");
        assert_eq!(print(&jar, &[&folder], &["a"]), print(&jar, &[&zip], &["a"]));
    }

    // gen-handshake / 生成器指纹 / 换了影响地形的东西
    #[test]
    fn 换了影响地形的东西() {
        let d = Dir::new("changed");
        let jar = d.zip("26.3.jar", &JAR);
        let (hut, fort) = (d.folder("hut", &HUT), d.folder("fort", &FORT));
        let was = print(&jar, &[&hut, &fort], &["a", "b"]);
        assert_eq!(was, print(&jar, &[&hut, &fort], &["a", "b"]), "前提：不改就一样");

        let mut files = HUT;
        files[1].1 = "hat";
        let changed = d.folder("changed", &files);
        assert_ne!(was, print(&jar, &[&changed, &fort], &["a", "b"]), "结构文件的内容");
        assert_ne!(was, print(&jar, &[&fort, &hut], &["a", "b"]), "先后");
        let other = d.zip("other.jar", &[("data/minecraft/worldgen/noise/cave.json", "2"), JAR[1]]);
        assert_ne!(was, print(&other, &[&hut, &fort], &["a", "b"]), "官方 jar");
        assert_ne!(was, print(&jar, &[&hut, &fort], &["a"]), "模组");
    }

    // gen-handshake / 生成器指纹 / 不影响地形的数据包
    #[test]
    fn 不影响地形的数据包() {
        let d = Dir::new("other");
        let jar = d.zip("26.3.jar", &JAR);
        let hut = d.folder("hut", &HUT);
        let tools = d.folder("tools", &[("data/t/function/go.mcfunction", "say hi"), ("data/t/tags/function/tick.json", "{}"), ("data/t/recipe/r.json", "{}")]);
        assert_eq!(print(&jar, &[&hut], &[]), print(&jar, &[&tools, &hut], &[]));
    }

    #[test]
    fn 包没了要报错() {
        let d = Dir::new("gone");
        assert!(Here { jar: Some(d.0.join("none.jar")), ..Default::default() }.fingerprint().is_err());
    }
}
