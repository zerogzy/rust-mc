//! 官方 `lwjgl-shaderc` 里的 shaderc，运行时从本机的游戏目录加载（design.md D7）。naga 编不了的几何着色器用它。

use crate::Stage;
use libloading::Library;
use sha1::{Digest, Sha1};
use std::ffi::{CStr, c_char, c_int, c_void};
use std::io::Read;
use std::path::{Path, PathBuf};

type Handle = *mut c_void;

pub struct Shaderc {
    /// 库的 SHA-1，算进翻译缓存的键
    pub id: String,
    /// 调试：全部阶段都用它编
    pub every: bool,
    compiler: Handle,
    options: Handle,
    compile: unsafe extern "C" fn(Handle, *const c_char, usize, c_int, *const c_char, *const c_char, Handle) -> Handle,
    status: unsafe extern "C" fn(Handle) -> c_int,
    length: unsafe extern "C" fn(Handle) -> usize,
    bytes: unsafe extern "C" fn(Handle) -> *const c_char,
    message: unsafe extern "C" fn(Handle) -> *const c_char,
    free: unsafe extern "C" fn(Handle),
    release: [(unsafe extern "C" fn(Handle), Handle); 2],
    _library: Library,
}

// shaderc.h：同一个 compiler 可以几个线程同时编；options 建好后只读
unsafe impl Send for Shaderc {}
unsafe impl Sync for Shaderc {}

const DLL: &str = "windows/x64/org/lwjgl/shaderc/shaderc.dll";

/// 从客户端 jar（`versions/<版本>/<版本>.jar`）旁边的版本文件找到官方库的 jar，核对 SHA-1，把 dll 解到 `cache` 下。
/// 返回 dll 的位置和库的 SHA-1。
pub fn unpack(client: &Path, cache: &Path) -> Result<(PathBuf, String), String> {
    if !cfg!(all(windows, target_arch = "x86_64")) {
        return Err("只支持 64 位 Windows 的官方库".into());
    }
    let file = client.with_extension("json");
    let text = std::fs::read(&file).map_err(|e| format!("读不了版本文件 {}：{e}", file.display()))?;
    let json: serde_json::Value = serde_json::from_slice(&text).map_err(|e| format!("版本文件 {} 读不懂：{e}", file.display()))?;
    let wanted = |l: &&serde_json::Value| l["name"].as_str().is_some_and(|n| n.starts_with("org.lwjgl:lwjgl-shaderc:") && n.ends_with(":natives-windows"));
    let library = json["libraries"].as_array().into_iter().flatten().find(wanted).ok_or("版本文件里没有 lwjgl-shaderc")?;
    let artifact = &library["downloads"]["artifact"];
    let (Some(path), Some(sha1)) = (artifact["path"].as_str(), artifact["sha1"].as_str()) else { return Err("版本文件里 lwjgl-shaderc 没有路径或 SHA-1".into()) };
    let plain = |c: std::path::Component| matches!(c, std::path::Component::Normal(_));
    if !Path::new(path).components().all(plain) || sha1.len() != 40 || !sha1.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("版本文件里 lwjgl-shaderc 的路径或 SHA-1 不对".into());
    }
    let root = client.ancestors().nth(3).ok_or("找不到游戏目录")?;
    let jar = root.join("libraries").join(path);
    let data = std::fs::read(&jar).map_err(|e| format!("读不了 {}：{e}", jar.display()))?;
    let got: String = Sha1::digest(&data).iter().map(|b| format!("{b:02x}")).collect();
    if !got.eq_ignore_ascii_case(sha1) {
        return Err(format!("{} 的 SHA-1 是 {got}，版本文件里写的是 {sha1}，不加载", jar.display()));
    }
    let mut dll = Vec::new();
    zip::ZipArchive::new(std::io::Cursor::new(data))
        .and_then(|mut z| Ok(z.by_name(DLL)?.read_to_end(&mut dll)?))
        .map_err(|e| format!("{} 里取不出 {DLL}：{e}", jar.display()))?;
    let dir = cache.join(format!("shaderc-{got}"));
    let to = dir.join("shaderc.dll");
    // 解过的也对一遍内容，被改过就重新写
    if std::fs::read(&to).ok().as_ref() != Some(&dll) {
        let temp = dir.join(format!("shaderc.{}.tmp", std::process::id()));
        let write = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&temp, &dll)).and_then(|()| std::fs::rename(&temp, &to));
        write.map_err(|e| format!("写不了 {}：{e}", to.display()))?;
    }
    Ok((to, got))
}

impl Shaderc {
    /// `every`：全部阶段都用它编，查画面不对时分清是翻译还是管线的问题。
    pub fn load(client: &Path, cache: &Path, every: bool) -> Result<Shaderc, String> {
        let (path, id) = unpack(client, cache)?;
        let bad = |e: libloading::Error| format!("加载 {} 失败：{e}", path.display());
        unsafe {
            let library = Library::new(&path).map_err(bad)?;
            macro_rules! get {
                ($name:literal) => {
                    *library.get($name).map_err(bad)?
                };
            }
            let new_compiler: unsafe extern "C" fn() -> Handle = get!(b"shaderc_compiler_initialize\0");
            let new_options: unsafe extern "C" fn() -> Handle = get!(b"shaderc_compile_options_initialize\0");
            let set_env: unsafe extern "C" fn(Handle, c_int, u32) = get!(b"shaderc_compile_options_set_target_env\0");
            let set_spirv: unsafe extern "C" fn(Handle, c_int) = get!(b"shaderc_compile_options_set_target_spirv\0");
            let quiet: unsafe extern "C" fn(Handle) = get!(b"shaderc_compile_options_set_suppress_warnings\0");
            let free_compiler = get!(b"shaderc_compiler_release\0");
            let free_options = get!(b"shaderc_compile_options_release\0");
            let (compile, status) = (get!(b"shaderc_compile_into_spv\0"), get!(b"shaderc_result_get_compilation_status\0"));
            let (length, bytes) = (get!(b"shaderc_result_get_length\0"), get!(b"shaderc_result_get_bytes\0"));
            let (message, free) = (get!(b"shaderc_result_get_error_message\0"), get!(b"shaderc_result_release\0"));
            let (compiler, options) = (new_compiler(), new_options());
            if compiler.is_null() || options.is_null() {
                return Err("shaderc 初始化失败".into());
            }
            // Vulkan 1.3、SPIR-V 1.3，和 naga 编的一样
            set_env(options, 0, 1 << 22 | 3 << 12);
            set_spirv(options, 0x0001_0300);
            quiet(options);
            Ok(Shaderc { id, every, compiler, options, compile, status, length, bytes, message, free, release: [(free_options, options), (free_compiler, compiler)], _library: library })
        }
    }

    pub fn compile(&self, glsl: &str, stage: Stage) -> Result<Vec<u32>, String> {
        let kind = match stage {
            Stage::Vertex => 0,
            Stage::Fragment => 1,
            Stage::Compute => 2,
            Stage::Geometry => 3,
            _ => return Err("没有接这个阶段".into()),
        };
        unsafe {
            let r = (self.compile)(self.compiler, glsl.as_ptr().cast(), glsl.len(), kind, c"shader".as_ptr(), c"main".as_ptr(), self.options);
            if r.is_null() {
                return Err("shaderc 没有给出结果".into());
            }
            let out = if (self.status)(r) == 0 {
                let data = std::slice::from_raw_parts((self.bytes)(r).cast::<u8>(), (self.length)(r));
                Ok(data.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
            } else {
                let m = (self.message)(r);
                let text = if m.is_null() { String::new() } else { CStr::from_ptr(m).to_string_lossy().into_owned() };
                Err(text.lines().take(4).collect::<Vec<_>>().join("；"))
            };
            (self.free)(r);
            out
        }
    }
}

impl Drop for Shaderc {
    fn drop(&mut self) {
        for (f, h) in self.release {
            unsafe { f(h) };
        }
    }
}

#[cfg(all(test, windows, target_arch = "x86_64"))]
mod tests {
    use super::*;
    use std::io::Write;

    /// 一个假的游戏目录，库的 jar 里是假的 dll。
    fn game(dir: &Path, sha1: &str) -> PathBuf {
        let version = dir.join("versions/1");
        let library = dir.join("libraries/a");
        std::fs::create_dir_all(&version).unwrap();
        std::fs::create_dir_all(&library).unwrap();
        let mut z = zip::ZipWriter::new(std::fs::File::create(library.join("s.jar")).unwrap());
        z.start_file(DLL, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(b"not a library").unwrap();
        z.finish().unwrap();
        let real: String = Sha1::digest(std::fs::read(library.join("s.jar")).unwrap()).iter().map(|b| format!("{b:02x}")).collect();
        let sha1 = if sha1.is_empty() { real } else { sha1.into() };
        let json = serde_json::json!({ "libraries": [{ "name": "org.lwjgl:lwjgl-shaderc:1:natives-windows", "downloads": { "artifact": { "path": "a/s.jar", "sha1": sha1 } } }] });
        std::fs::write(version.join("1.json"), json.to_string()).unwrap();
        version.join("1.jar")
    }

    #[test]
    fn a_library_with_the_wrong_hash_is_not_unpacked() {
        let dir = std::env::temp_dir().join(format!("rmc-test-shaderc-{}", std::process::id()));
        let cache = dir.join("cache");
        let bad = game(&dir.join("bad"), &"0".repeat(40));
        let e = Shaderc::load(&bad, &cache, false).err().expect("哈希不对还加载了");
        assert!(e.contains("SHA-1") && e.contains("不加载"), "{e}");
        assert!(!cache.exists(), "不该解出东西");
        // 哈希对的解得出来；解出来的被改过，下次换回去
        let good = game(&dir.join("good"), "");
        let (dll, _) = unpack(&good, &cache).unwrap();
        assert_eq!(std::fs::read(&dll).unwrap(), b"not a library");
        std::fs::write(&dll, b"changed").unwrap();
        unpack(&good, &cache).unwrap();
        assert_eq!(std::fs::read(&dll).unwrap(), b"not a library");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
