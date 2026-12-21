//! 模块参数：从 WGSL 文件开头的注释里读声明，生成 WGSL 结构体，并把参数值打包成 uniform 字节。
//!
//! 声明格式（每行一条，以 `//!` 开头）：
//!   //! name: 体积云
//!   //! kind: clouds                       （lighting / sky / clouds / tonemap / generic）
//!   //! section: 第一层                    （面板里的分组标题）
//!   //! param coverage: float = 0.45 [0, 1] "覆盖率"
//!   //! param steps: int = 64 [8, 256] "步进次数"
//!   //! param on: bool = true "启用"
//!   //! param tint: color = 1 0.9 0.8 "颜色"
//!   //! param op: enum = 3 [无|Reinhard|ACES|AgX] "色调映射"
//!   //! load tex3d_0 = 目录/文件.bin 128 128 128 rgba8   （从文件加载共享纹理：tex3d_0 / tex3d_1 是 3D，tex2d_0 是 2D）
//!   //! load tex2d_0 = 目录/文件.png

use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub enum ParamKind {
    Float { min: f32, max: f32 },
    Int { min: i32, max: i32 },
    Bool,
    Color,
    Enum { options: Vec<String> },
}

#[derive(Clone, Debug, PartialEq)]
pub enum ParamValue {
    Float(f32),
    Int(i32),
    Bool(bool),
    Color([f32; 3]),
}

#[derive(Clone, Debug)]
pub struct ParamDef {
    pub id: String,
    pub label: String,
    pub kind: ParamKind,
    pub default: ParamValue,
    /// 属于哪个分组（面板标题）；空字符串 = 不分组。
    pub section: String,
}

/// 从文件加载到共享纹理的声明。
#[derive(Clone, Debug, PartialEq)]
pub struct Load {
    /// tex3d_0 / tex3d_1 / tex2d_0
    pub target: String,
    /// 相对 shaders 目录的路径。
    pub path: String,
    /// 原始数据的尺寸（png 不用写）。
    pub dims: Vec<u32>,
    /// rgba8 / rgb8（png 不用写）。
    pub format: String,
}

#[derive(Clone, Debug, Default)]
pub struct Header {
    pub name: String,
    pub kind: String,
    pub params: Vec<ParamDef>,
    pub loads: Vec<Load>,
}

fn parse_floats(s: &str) -> Vec<f32> {
    s.split(|c: char| c.is_whitespace() || c == ',').filter(|t| !t.is_empty()).filter_map(|t| t.parse().ok()).collect()
}

/// 读文件开头的声明。出错时返回 (行号, 说明)。
pub fn parse_header(src: &str) -> Result<Header, String> {
    let mut h = Header { kind: "generic".into(), ..Default::default() };
    let mut section = String::new();
    for (ln, line) in src.lines().enumerate() {
        let Some(rest) = line.trim_start().strip_prefix("//!") else { continue };
        let rest = rest.trim();
        let err = |m: &str| format!("第 {} 行：{m}：{line}", ln + 1);
        if let Some(v) = rest.strip_prefix("name:") {
            h.name = v.trim().to_string();
        } else if let Some(v) = rest.strip_prefix("kind:") {
            h.kind = v.trim().to_string();
        } else if let Some(v) = rest.strip_prefix("load ") {
            let (target, rest) = v.split_once('=').ok_or_else(|| err("缺少 ="))?;
            let target = target.trim().to_string();
            if !["tex3d_0", "tex3d_1", "tex2d_0", "tex2d_1", "tex2d_2", "tex2d_3"].contains(&target.as_str()) {
                return Err(err("load 的目标只能是 tex3d_0、tex3d_1、tex2d_0..tex2d_3"));
            }
            let mut parts = rest.split_whitespace();
            let path = parts.next().ok_or_else(|| err("缺少文件路径"))?.to_string();
            let mut dims = Vec::new();
            let mut format = String::new();
            for p in parts {
                match p.parse::<u32>() {
                    Ok(n) => dims.push(n),
                    Err(_) => format = p.to_lowercase(),
                }
            }
            h.loads.push(Load { target, path, dims, format });
        } else if let Some(v) = rest.strip_prefix("section:") {
            section = v.trim().to_string();
        } else if let Some(v) = rest.strip_prefix("param ") {
            // id: type = default [range] "label"
            let (id, rest) = v.split_once(':').ok_or_else(|| err("缺少冒号"))?;
            let id = id.trim().to_string();
            if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return Err(err("参数名只能用英文字母、数字、下划线"));
            }
            let (ty, rest) = rest.split_once('=').ok_or_else(|| err("缺少 ="))?;
            let ty = ty.trim();
            let (rest, label) = match rest.find('"') {
                Some(i) => (&rest[..i], rest[i + 1..].trim_end_matches('"').to_string()),
                None => (rest, id.clone()),
            };
            let (def, range) = match rest.find('[') {
                Some(i) => (rest[..i].trim(), Some(rest[i + 1..].trim().trim_end_matches(']').trim())),
                None => (rest.trim(), None),
            };
            let (kind, default) = match ty {
                "float" => {
                    let r = range.map(parse_floats).unwrap_or_default();
                    let d = *parse_floats(def).first().ok_or_else(|| err("默认值不是数字"))?;
                    let (min, max) = if r.len() == 2 { (r[0], r[1]) } else { (0.0, 1.0) };
                    (ParamKind::Float { min, max }, ParamValue::Float(d))
                }
                "int" => {
                    let r = range.map(parse_floats).unwrap_or_default();
                    let d = *parse_floats(def).first().ok_or_else(|| err("默认值不是数字"))? as i32;
                    let (min, max) = if r.len() == 2 { (r[0] as i32, r[1] as i32) } else { (0, 100) };
                    (ParamKind::Int { min, max }, ParamValue::Int(d))
                }
                "bool" => (ParamKind::Bool, ParamValue::Bool(matches!(def, "true" | "1"))),
                "color" => {
                    let v = parse_floats(def);
                    if v.len() != 3 {
                        return Err(err("颜色要 3 个数"));
                    }
                    (ParamKind::Color, ParamValue::Color([v[0], v[1], v[2]]))
                }
                "enum" => {
                    let options: Vec<String> = range.unwrap_or("").split('|').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                    if options.is_empty() {
                        return Err(err("枚举要在 [] 里写选项，用 | 分隔"));
                    }
                    let d = *parse_floats(def).first().ok_or_else(|| err("默认值不是数字"))? as i32;
                    (ParamKind::Enum { options }, ParamValue::Int(d))
                }
                other => return Err(err(&format!("不认识的类型 {other}"))),
            };
            h.params.push(ParamDef { id, label, kind, default, section: section.clone() });
        }
    }
    if h.name.is_empty() {
        h.name = "未命名模块".into();
    }
    Ok(h)
}

/// 生成 WGSL 结构体 `Params`。
pub fn wgsl_struct(params: &[ParamDef]) -> String {
    let mut s = String::from("struct Params {\n");
    for p in params {
        let ty = match p.kind {
            ParamKind::Float { .. } => "f32",
            ParamKind::Int { .. } | ParamKind::Enum { .. } => "i32",
            ParamKind::Bool => "u32",
            ParamKind::Color => "vec3<f32>",
        };
        s += &format!("    {}: {},\n", p.id, ty);
    }
    if params.is_empty() {
        s += "    _unused: vec4<f32>,\n";
    }
    s += "}\n";
    s
}

/// 按 WGSL uniform 布局规则打包（标量 4 字节对齐，vec3 16 字节对齐，结构体整体 16 字节对齐）。
pub fn pack(params: &[ParamDef], values: &[ParamValue]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    for (p, v) in params.iter().zip(values) {
        let (align, bytes): (usize, Vec<u8>) = match (&p.kind, v) {
            (_, ParamValue::Float(f)) => (4, f.to_le_bytes().to_vec()),
            (_, ParamValue::Int(i)) => (4, i.to_le_bytes().to_vec()),
            (_, ParamValue::Bool(b)) => (4, (*b as u32).to_le_bytes().to_vec()),
            (_, ParamValue::Color(c)) => (16, c.iter().flat_map(|f| f.to_le_bytes()).collect()),
        };
        while out.len() % align != 0 {
            out.push(0);
        }
        out.extend(bytes);
    }
    if out.is_empty() {
        out.resize(16, 0);
    }
    while out.len() % 16 != 0 {
        out.push(0);
    }
    out
}

pub fn to_json(v: &ParamValue) -> Value {
    match v {
        ParamValue::Float(f) => Value::from(*f),
        ParamValue::Int(i) => Value::from(*i),
        ParamValue::Bool(b) => Value::from(*b),
        ParamValue::Color(c) => Value::from(c.to_vec()),
    }
}

/// 从 JSON 读回参数值；类型不对就用默认值。
pub fn from_json(def: &ParamDef, v: &Value) -> ParamValue {
    match &def.kind {
        ParamKind::Float { .. } => v.as_f64().map(|f| ParamValue::Float(f as f32)),
        ParamKind::Int { .. } | ParamKind::Enum { .. } => v.as_i64().map(|i| ParamValue::Int(i as i32)),
        ParamKind::Bool => v.as_bool().map(ParamValue::Bool),
        ParamKind::Color => v.as_array().filter(|a| a.len() == 3).map(|a| {
            let f = |i: usize| a[i].as_f64().unwrap_or(1.0) as f32;
            ParamValue::Color([f(0), f(1), f(2)])
        }),
    }
    .unwrap_or_else(|| def.default.clone())
}
