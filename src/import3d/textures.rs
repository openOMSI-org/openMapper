//! The imported object's textures written into its `texture` folder: copied as they are where
//! OMSI 2 reads them, or brought to a size and format it reads (power-of-two sides, PNG, or a
//! compressed DDS with mipmaps).

use std::path::Path;

use omsi_texture::bc::{self, Bc};

use super::build::TexOut;
use super::options::{Options, PowerOfTwo, TexFormat};
use super::scene::Texture;

/// What OMSI 2 itself reads (openOMSI reads more: `.webp`, `.tif`, `.ktx2` ...).
pub const OMSI2: [&str; 6] = ["dds", "bmp", "tga", "jpg", "jpeg", "png"];

fn ext_of(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// The size a `w` by `h` picture is written at.
pub fn target_size(w: u32, h: u32, o: &Options) -> (u32, u32) {
    let (mut w, mut h) = (w.max(1), h.max(1));
    if o.max_size > 0 && w.max(h) > o.max_size {
        let k = o.max_size as f32 / w.max(h) as f32;
        w = ((w as f32 * k).round() as u32).max(1);
        h = ((h as f32 * k).round() as u32).max(1);
    }
    let pot = |x: u32| -> u32 {
        let up = x.next_power_of_two();
        let down = if up == x { x } else { up / 2 };
        let v = match o.power_of_two {
            PowerOfTwo::Off => x,
            PowerOfTwo::Up => up,
            PowerOfTwo::Down => down.max(1),
            PowerOfTwo::Nearest => if x - down <= up - x { down.max(1) } else { up },
        };
        // (never past the largest size allowed)
        if o.max_size > 0 && v > o.max_size { down.max(1) } else { v }
    };
    let (mut w, mut h) = (pot(w), pot(h));
    // (DXT's blocks are 4 by 4: Direct3D 9 wants a compressed texture's sides in whole blocks)
    if o.tex_format == TexFormat::Dds && o.power_of_two == PowerOfTwo::Off {
        w = w.div_ceil(4) * 4;
        h = h.div_ceil(4) * 4;
    }
    (w, h)
}

/// The ending a texture is written with, and its size.
pub fn plan(t: &Texture, o: &Options) -> (&'static str, (u32, u32)) {
    let size = target_size(t.img.width(), t.img.height(), o);
    let resized = size != t.img.dimensions();
    let ext = match o.tex_format {
        TexFormat::Png => "png",
        TexFormat::Dds => "dds",
        TexFormat::Keep => match t.file.as_deref().map(ext_of) {
            Some(e) if !resized => OMSI2.iter().copied().find(|x| *x == e).unwrap_or("png"),
            _ => "png",
        },
    };
    (ext, size)
}

/// Write each texture into `dir`; `step` is told how far it got.
pub fn write_all(dir: &Path, out: &[TexOut], step: &dyn Fn(usize)) -> anyhow::Result<usize> {
    std::fs::create_dir_all(dir)?;
    let mut files = 0;
    for (i, t) in out.iter().enumerate() {
        step(i);
        files += write(dir, t)?;
    }
    Ok(files)
}

fn write(dir: &Path, t: &TexOut) -> anyhow::Result<usize> {
    let to = dir.join(&t.name);
    let ext = ext_of(&to);
    let mut files = 1;
    match t.tex.file.as_deref() {
        // (as it is: no quality lost, its mipmaps kept)
        Some(f) if ext_of(f) == ext && t.size == t.tex.img.dimensions() => {
            std::fs::copy(f, &to)?;
        }
        _ => {
            let img = if t.size == t.tex.img.dimensions() { (*t.tex.img).clone() } else { image::imageops::resize(&*t.tex.img, t.size.0, t.size.1, image::imageops::FilterType::Lanczos3) };
            match ext.as_str() {
                "dds" => std::fs::write(&to, dds_dxt(&img, t.alpha))?,
                _ => img.save(&to)?,
            }
        }
    }
    // the PBR maps found beside a colour texture's file, under its new name
    if let (true, Some(f)) = (t.siblings, t.tex.file.as_deref()) {
        let old = f.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        let new = to.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        for p in crate::import::pbr_siblings(f) {
            let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let suffix = &stem[old.len().min(stem.len())..];
            let name = format!("{new}{suffix}.{}", ext_of(&p));
            std::fs::copy(&p, dir.join(name))?;
            files += 1;
        }
    }
    Ok(files)
}

/// A compressed DDS with all its mipmaps: DXT1 for an opaque picture (its cut-out texels
/// punched through for alpha testing), DXT5 for one that fades.
pub fn dds_dxt(img: &image::RgbaImage, alpha: u8) -> Vec<u8> {
    let format = match alpha {
        0 => Bc::Bc1 { punch: false },
        1 => Bc::Bc1 { punch: true },
        _ => Bc::Bc3,
    };
    let (w, h) = img.dimensions();
    let mut levels = vec![(img.as_raw().clone(), w, h)];
    while let Some((px, lw, lh)) = levels.last().filter(|(_, lw, lh)| *lw > 1 || *lh > 1) {
        // (a see-through picture's colours weighted by their cover, so its edges do not darken)
        let next = if alpha > 0 { bc::downsample_alpha_weighted(px, *lw, *lh) } else { bc::downsample(px, *lw, *lh) };
        levels.push(next);
    }
    let blocks: Vec<Vec<u8>> = levels.iter().map(|(px, lw, lh)| bc::encode(px, *lw, *lh, format).0).collect();
    let mut out = Vec::with_capacity(128 + blocks.iter().map(|b| b.len()).sum::<usize>());
    let put = |out: &mut Vec<u8>, v: u32| out.extend_from_slice(&v.to_le_bytes());
    out.extend_from_slice(b"DDS ");
    put(&mut out, 124);
    // caps, height, width, pixel format, mipmap count, linear size
    put(&mut out, 0x1 | 0x2 | 0x4 | 0x1000 | 0x20000 | 0x80000);
    put(&mut out, h);
    put(&mut out, w);
    put(&mut out, blocks[0].len() as u32);
    put(&mut out, 0);
    put(&mut out, levels.len() as u32);
    for _ in 0..11 {
        put(&mut out, 0);
    }
    put(&mut out, 32);
    put(&mut out, 0x4); // DDPF_FOURCC
    out.extend_from_slice(if matches!(format, Bc::Bc3) { b"DXT5" } else { b"DXT1" });
    for _ in 0..5 {
        put(&mut out, 0);
    }
    put(&mut out, 0x1000 | 0x8 | 0x400000); // texture, complex, mipmap
    for _ in 0..4 {
        put(&mut out, 0);
    }
    for b in blocks {
        out.extend_from_slice(&b);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sides_become_powers_of_two_within_the_largest_size() {
        let o = |p, max| Options { power_of_two: p, max_size: max, ..Default::default() };
        assert_eq!(target_size(300, 100, &o(PowerOfTwo::Off, 0)), (300, 100));
        assert_eq!(target_size(300, 100, &o(PowerOfTwo::Nearest, 0)), (256, 128));
        assert_eq!(target_size(300, 100, &o(PowerOfTwo::Up, 0)), (512, 128));
        assert_eq!(target_size(300, 100, &o(PowerOfTwo::Down, 0)), (256, 64));
        assert_eq!(target_size(4000, 1000, &o(PowerOfTwo::Up, 1024)), (1024, 256));
        let dds = Options { tex_format: TexFormat::Dds, ..o(PowerOfTwo::Off, 0) };
        assert_eq!(target_size(30, 10, &dds), (32, 12));
    }

    #[test]
    fn a_file_omsi_2_reads_is_copied_and_others_become_png() {
        let t = |name: &str, w| Texture::new(Some(std::path::PathBuf::from(name)), "t", image::RgbaImage::new(w, w));
        let keep = Options { tex_format: TexFormat::Keep, power_of_two: PowerOfTwo::Off, ..Default::default() };
        assert_eq!(plan(&t("a.jpg", 64), &keep).0, "jpg");
        assert_eq!(plan(&t("a.webp", 64), &keep).0, "png");
        assert_eq!(plan(&t("a.tga", 100), &Options { power_of_two: PowerOfTwo::Nearest, ..keep.clone() }), ("png", (128, 128)));
        assert_eq!(plan(&t("a.png", 64), &Options { tex_format: TexFormat::Dds, ..keep }).0, "dds");
    }

    #[test]
    fn a_compressed_dds_reads_back_with_its_mipmaps_and_cut_out() {
        let img = image::RgbaImage::from_fn(16, 8, |x, _| if x < 8 { image::Rgba([250, 10, 10, 255]) } else { image::Rgba([0, 0, 0, 0]) });
        for (alpha, kind) in [(0u8, "DXT1"), (1, "DXT1"), (2, "DXT5")] {
            let dds = dds_dxt(&img, alpha);
            assert_eq!(&dds[84..88], kind.as_bytes());
            // 16×8, 8×4, 4×2, 2×1, 1×1
            assert_eq!(u32::from_le_bytes(dds[28..32].try_into().unwrap()), 5);
            let back = omsi_texture::dds::decode(&dds).unwrap();
            assert_eq!((back.width, back.height), (16, 8));
            let px = |x: usize| &back.rgba[x * 4..x * 4 + 4];
            assert!(px(2)[0] > 200 && px(2)[1] < 40);
            if alpha > 0 {
                assert!(px(12)[3] < 20, "{alpha}: the clear half is clear");
            }
        }
    }
}
