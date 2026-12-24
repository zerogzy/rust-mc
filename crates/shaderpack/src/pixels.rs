//! 自定义贴图的原始数据（`texture.… = 文件 TEXTURE_3D RGBA32F 宽 高 深 RGBA FLOAT`）换成显卡直接能用的四通道。

use crate::Texture;

/// 四通道、一整块的像素。`format` 是 `RGBA8`、`RGBA16F` 这样的名字。
#[derive(Clone, Debug, PartialEq)]
pub struct Pixels {
    pub format: &'static str,
    pub size: [u32; 3],
    pub bytes: Vec<u8>,
}

/// 只换通道的个数和次序，数值原样；没写的通道照 OpenGL 补 0、0、0、1，内部格式里没有的通道也是。
pub fn raw(t: &Texture, data: &[u8]) -> Result<Pixels, String> {
    let Texture::Raw { format, size, pixel_format, pixel_type, .. } = t else { return Err("不是原始数据".into()) };
    let integer = pixel_format.ends_with("_INTEGER");
    // 每个通道几字节、整数的和归一化的各用什么格式、1 怎么写
    let (width, int, float, one): (usize, _, _, &[u8]) = match (pixel_type.as_str(), integer) {
        ("UNSIGNED_BYTE", i) => (1, "RGBA8UI", "RGBA8", if i { &[1] } else { &[255] }),
        ("BYTE", i) => (1, "RGBA8I", "RGBA8_SNORM", if i { &[1] } else { &[127] }),
        ("UNSIGNED_SHORT", i) => (2, "RGBA16UI", "RGBA16", if i { &[1, 0] } else { &[255, 255] }),
        ("SHORT", i) => (2, "RGBA16I", "RGBA16_SNORM", if i { &[1, 0] } else { &[255, 127] }),
        ("UNSIGNED_INT", true) => (4, "RGBA32UI", "", &[1, 0, 0, 0]),
        ("INT", true) => (4, "RGBA32I", "", &[1, 0, 0, 0]),
        ("HALF_FLOAT", false) => (2, "", "RGBA16F", &[0, 0x3c]),
        ("FLOAT", false) => (4, "", "RGBA32F", &[0, 0, 0x80, 0x3f]),
        _ => return Err(format!("不支持 {pixel_format} {pixel_type} 的原始数据")),
    };
    let order: &[usize] = match pixel_format.trim_end_matches("_INTEGER") {
        "RED" => &[0],
        "RG" => &[0, 1],
        "RGB" => &[0, 1, 2],
        "BGR" => &[2, 1, 0],
        "RGBA" => &[0, 1, 2, 3],
        _ => &[2, 1, 0, 3],
    };
    let kept = match format.trim_start_matches(|c: char| !c.is_ascii_uppercase()) {
        f if f.starts_with("RGBA") || f.starts_with("RGB10_A2") || f.starts_with("RGB5_A1") => 4,
        f if f.starts_with("RGB") || f.starts_with("R11F") || f.starts_with("R3_G3") => 3,
        f if f.starts_with("RG") => 2,
        _ => 1,
    };
    let size = size.map(|n| n.max(1));
    let texel = width * order.len();
    let count = size.iter().try_fold(1usize, |a, n| a.checked_mul(*n as usize)).filter(|n| *n <= 1 << 28).ok_or("贴图太大")?;
    let data = data.get(..count * texel).ok_or_else(|| format!("文件只有 {} 字节，要 {}", data.len(), count * texel))?;
    let mut bytes = vec![0; count * 4 * width];
    for (from, to) in data.chunks_exact(texel).zip(bytes.chunks_exact_mut(4 * width)) {
        to[3 * width..].copy_from_slice(one);
        for (i, c) in order.iter().enumerate().filter(|(_, c)| **c < kept) {
            to[c * width..][..width].copy_from_slice(&from[i * width..][..width]);
        }
    }
    Ok(Pixels { format: if integer { int } else { float }, size, bytes })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TextureDim;

    fn t(format: &str, pixel_format: &str, pixel_type: &str, size: [u32; 3]) -> Texture {
        let s = |x: &str| x.to_string();
        Texture::Raw { path: s("a"), dim: TextureDim::D3, format: s(format), size, pixel_format: s(pixel_format), pixel_type: s(pixel_type), blur: true, clamp: true }
    }

    #[test]
    fn missing_channels_are_filled() {
        let p = raw(&t("RGB8", "RGB", "UNSIGNED_BYTE", [2, 1, 1]), &[1, 2, 3, 4, 5, 6]).unwrap();
        assert_eq!((p.format, p.bytes), ("RGBA8", vec![1, 2, 3, 255, 4, 5, 6, 255]));
        let p = raw(&t("R8", "BGRA", "UNSIGNED_BYTE", [1, 0, 0]), &[1, 2, 3, 4]).unwrap();
        assert_eq!((p.size, p.bytes), ([1; 3], vec![3, 0, 0, 255]));
        let p = raw(&t("RG32F", "RG", "FLOAT", [1, 1, 1]), &[0, 0, 0, 64, 0, 0, 64, 64]).unwrap();
        assert_eq!((p.format, p.bytes), ("RGBA32F", [2f32, 3.0, 0.0, 1.0].iter().flat_map(|x| x.to_le_bytes()).collect()));
    }

    #[test]
    fn short_or_odd_data_is_refused() {
        assert!(raw(&t("RGBA8", "RGBA", "UNSIGNED_BYTE", [2, 2, 2]), &[0; 31]).unwrap_err().contains("要 32"));
        assert!(raw(&t("RGBA8", "RGBA", "UNSIGNED_BYTE", [u32::MAX; 3]), &[]).is_err());
        assert!(raw(&t("RGB565", "RGB", "UNSIGNED_SHORT_5_6_5", [1, 1, 1]), &[0; 2]).is_err());
    }
}
