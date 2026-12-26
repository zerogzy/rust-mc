//! 皮肤、披风的 PNG：先看头里的尺寸再解码，重新编码成 RGBA8，只留像素。
//! 尺寸照《Yggdrasil 服务端技术规范》「用户上传材质的安全性」和 blessing-skin 的 `SkinlibController::handleUpload`。

use std::io::Cursor;

use crate::model::TextureKind;

/// RGBA8 的图。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum BadImage {
    /// 不是 PNG，或者坏了。
    NotPng,
    TooWide(u32),
    Size(u32, u32),
}

impl Image {
    pub fn blank(width: usize, height: usize) -> Image {
        Image { width, height, rgba: vec![0; width * height * 4] }
    }

    pub fn get(&self, x: usize, y: usize) -> [u8; 4] {
        let i = (y * self.width + x) * 4;
        self.rgba[i..i + 4].try_into().unwrap()
    }

    pub fn set(&mut self, x: usize, y: usize, pixel: [u8; 4]) {
        let i = (y * self.width + x) * 4;
        self.rgba[i..i + 4].copy_from_slice(&pixel);
    }

    /// `allowed` 看头里的宽高，说不行就不解码。
    pub fn decode(bytes: &[u8], allowed: impl FnOnce(u32, u32) -> Result<(), BadImage>) -> Result<Image, BadImage> {
        let mut decoder = png::Decoder::new(Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
        let (w, h) = {
            let info = decoder.read_header_info().map_err(|_| BadImage::NotPng)?;
            (info.width, info.height)
        };
        allowed(w, h)?;
        let mut reader = decoder.read_info().map_err(|_| BadImage::NotPng)?;
        let mut buf = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buf).map_err(|_| BadImage::NotPng)?;
        buf.truncate(info.buffer_size());
        let rgba = match info.color_type {
            png::ColorType::Rgba => buf,
            png::ColorType::GrayscaleAlpha => buf.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
            png::ColorType::Rgb => buf.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
            png::ColorType::Grayscale => buf.iter().flat_map(|g| [*g, *g, *g, 255]).collect(),
            png::ColorType::Indexed => return Err(BadImage::NotPng),
        };
        if rgba.len() != w as usize * h as usize * 4 {
            return Err(BadImage::NotPng);
        }
        Ok(Image { width: w as usize, height: h as usize, rgba })
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, self.width as u32, self.height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Best);
        let mut writer = encoder.write_header().expect("写到内存里");
        writer.write_image_data(&self.rgba).expect("像素数和尺寸对得上");
        writer.finish().expect("写到内存里");
        out
    }
}

/// 检查上传的材质，返回重新编码过的文件。
pub fn clean(bytes: &[u8], kind: TextureKind, max_width: u32) -> Result<Vec<u8>, BadImage> {
    let image = Image::decode(bytes, |w, h| {
        if w > max_width {
            return Err(BadImage::TooWide(w));
        }
        let times = |a: u32, b: u32| w > 0 && w % a == 0 && h % b == 0 && w / a == h / b;
        let fits = match kind {
            TextureKind::Steve => times(64, 64) || times(64, 32),
            TextureKind::Alex => times(64, 64),
            TextureKind::Cape => times(64, 32) || times(22, 17),
        };
        if fits { Ok(()) } else { Err(BadImage::Size(w, h)) }
    })?;
    Ok(pad_cape(image).encode())
}

/// 22x17 整数倍的披风用透明像素补成 64x32 的整数倍；别的原样。
fn pad_cape(image: Image) -> Image {
    if image.width % 64 == 0 {
        return image;
    }
    let scale = image.width / 22;
    let mut out = Image::blank(64 * scale, 32 * scale);
    for y in 0..image.height {
        for x in 0..image.width {
            out.set(x, y, image.get(x, y));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: usize, height: usize) -> Image {
        let mut image = Image::blank(width, height);
        for (i, b) in image.rgba.iter_mut().enumerate() {
            *b = (i * 7 % 251) as u8;
        }
        image
    }

    fn any(_: u32, _: u32) -> Result<(), BadImage> {
        Ok(())
    }

    #[test]
    fn sizes() {
        use TextureKind::*;
        for (w, h, kind, good) in [
            (64, 64, Steve, true),
            (64, 32, Steve, true),
            (128, 64, Steve, true),
            (64, 64, Alex, true),
            (64, 32, Alex, false),
            (64, 32, Cape, true),
            (22, 17, Cape, true),
            (44, 34, Cape, true),
            (64, 64, Cape, false),
            (63, 64, Steve, false),
            (32, 32, Steve, false),
            (64, 96, Steve, false),
        ] {
            let out = clean(&picture(w, h).encode(), kind, 8192);
            assert_eq!(out.is_ok(), good, "{w}x{h} {kind:?}");
        }
        assert_eq!(clean(&picture(128, 128).encode(), Steve, 64), Err(BadImage::TooWide(128)));
    }

    #[test]
    fn huge_header_is_refused_before_decoding() {
        // 把 64x64 的头改成 60000x60000，重算 CRC；真去解码会要 14 GB
        let mut bytes = picture(64, 64).encode();
        bytes[16..20].copy_from_slice(&60000_u32.to_be_bytes());
        bytes[20..24].copy_from_slice(&60000_u32.to_be_bytes());
        let crc = crc32(&bytes[12..29]);
        bytes[29..33].copy_from_slice(&crc.to_be_bytes());
        assert_eq!(clean(&bytes, TextureKind::Steve, 8192), Err(BadImage::TooWide(60000)));
    }

    fn crc32(bytes: &[u8]) -> u32 {
        !bytes.iter().fold(!0u32, |c, b| (0..8).fold(c ^ u32::from(*b), |c, _| if c & 1 == 1 { c >> 1 ^ 0xedb8_8320 } else { c >> 1 }))
    }

    #[test]
    fn padded_cape_keeps_pixels() {
        let cape = picture(44, 34);
        let out = Image::decode(&clean(&cape.encode(), TextureKind::Cape, 8192).unwrap(), any).unwrap();
        assert_eq!((out.width, out.height), (128, 64));
        for y in 0..64 {
            for x in 0..128 {
                let want = if x < 44 && y < 34 { cape.get(x, y) } else { [0; 4] };
                assert_eq!(out.get(x, y), want, "{x},{y}");
            }
        }
    }

    #[test]
    fn palette_and_grey_become_rgba() {
        let mut bytes = Vec::new();
        let mut e = png::Encoder::new(&mut bytes, 64, 32);
        e.set_color(png::ColorType::Indexed);
        e.set_depth(png::BitDepth::Eight);
        e.set_palette(vec![10, 20, 30, 40, 50, 60]);
        e.set_trns(vec![255, 0]);
        let mut w = e.write_header().unwrap();
        w.write_image_data(&(0..64 * 32).map(|i| (i % 2) as u8).collect::<Vec<_>>()).unwrap();
        w.finish().unwrap();
        let image = Image::decode(&clean(&bytes, TextureKind::Steve, 8192).unwrap(), any).unwrap();
        assert_eq!(image.get(0, 0), [10, 20, 30, 255]);
        assert_eq!(image.get(1, 0), [40, 50, 60, 0]);
    }

    #[test]
    fn garbage() {
        assert_eq!(clean(b"hello", TextureKind::Steve, 8192), Err(BadImage::NotPng));
        let whole = picture(64, 64).encode();
        assert_eq!(clean(&whole[..whole.len() / 2], TextureKind::Steve, 8192), Err(BadImage::NotPng));
    }
}
