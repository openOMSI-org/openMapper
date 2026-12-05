//! Pictures as models use them: read from any format OMSI or other tools use, their alpha
//! classed as OMSI's `[matl_alpha]` takes it, and PBR maps packed into the `_orm` picture
//! openOMSI finds beside a texture. (The models themselves are read by `import3d`.)

use std::path::Path;

/// How a picture's alpha is to be used: 0 if it is all opaque, 1 if it is cut out (nearly
/// every pixel fully there or fully gone: leaves, fences), 2 if it fades (glass).
pub fn alpha_of(img: &image::RgbaImage) -> u8 {
    alpha_of_pixels(img.pixels().map(|p| p[3]))
}

/// `alpha_of` over the alpha bytes alone, so a picture that is already decoded (an
/// `omsi_texture::Image`) need not be copied into a `RgbaImage` to be classified.
pub fn alpha_of_pixels(alphas: impl Iterator<Item = u8>) -> u8 {
    let (mut clear, mut mid) = (0usize, 0usize);
    for a in alphas {
        match a {
            250..=255 => {}
            0..=10 => clear += 1,
            _ => mid += 1,
        }
    }
    match (clear + mid, mid) {
        (0, _) => 0,
        (t, m) if m * 20 > t => 2,
        _ => 1,
    }
}

/// Read a picture out of memory or a file into RGBA, whatever OMSI-supported or common
/// format it is in (png, jpg, bmp, tga, dds, tiff, webp).
pub fn picture(bytes: Option<&[u8]>, file: Option<&Path>) -> Option<image::RgbaImage> {
    if let Some(b) = bytes.filter(|b| !b.is_empty()) {
        if let Ok(i) = image::load_from_memory(b) {
            return Some(i.to_rgba8());
        }
    }
    let f = file?;
    if !f.is_file() {
        return None;
    }
    if let Ok(i) = image::open(f) {
        return Some(i.to_rgba8());
    }
    let i = omsi_texture::decode_file(f).ok()?;
    image::RgbaImage::from_raw(i.width, i.height, i.rgba)
}

/// Occlusion, roughness, metalness packed into one picture of the largest's size (any may
/// be missing: a value stands in for it).
pub fn pack_orm(ao: Option<(&image::RgbaImage, usize)>, rough: (Option<(&image::RgbaImage, usize)>, f32), metal: (Option<(&image::RgbaImage, usize)>, f32)) -> image::RgbaImage {
    let size = [ao.map(|a| a.0), rough.0.map(|r| r.0), metal.0.map(|m| m.0)].into_iter().flatten().map(|i| i.dimensions()).max_by_key(|d| d.0 * d.1).unwrap_or((4, 4));
    let fit = |i: &image::RgbaImage| if i.dimensions() == size { i.clone() } else { image::imageops::resize(i, size.0, size.1, image::imageops::FilterType::Triangle) };
    let (ao, r, m) = (ao.map(|(i, c)| (fit(i), c)), rough.0.map(|(i, c)| (fit(i), c)), metal.0.map(|(i, c)| (fit(i), c)));
    image::RgbaImage::from_fn(size.0, size.1, |x, y| {
        let ch = |src: &Option<(image::RgbaImage, usize)>, k: f32| src.as_ref().map(|(i, c)| (i.get_pixel(x, y)[*c] as f32 * k).round() as u8).unwrap_or((k * 255.0).round() as u8);
        image::Rgba([ch(&ao, 1.0), ch(&r, rough.1), ch(&m, metal.1), 255])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture whose texels are clear or solid, only the antialiased outline between: the
    /// parked buses and vans the Hong Kong maps paint onto a hard-edged picture (measured at
    /// 0.31–0.47 % partial texels over 86–94 % solid ones).
    fn a_cut_out_picture() -> image::RgbaImage {
        let mut img = image::RgbaImage::from_pixel(128, 128, image::Rgba([0, 0, 0, 0]));
        for y in 4..124 {
            for x in 4..124 {
                img.put_pixel(x, y, image::Rgba([180, 150, 90, 255]));
            }
        }
        // (the outline: a few texels at half alpha, as an antialiased edge leaves them)
        for x in 4..64 {
            img.put_pixel(x, 4, image::Rgba([180, 150, 90, 128]));
        }
        img
    }

    #[test]
    fn a_picture_is_read_as_opaque_cut_out_or_fading() {
        // (all there: nothing to cut out)
        assert_eq!(alpha_of(&image::RgbaImage::from_pixel(8, 8, image::Rgba([1, 2, 3, 255]))), 0);
        // (a hard edge with an antialiased outline: what a parked bus is painted on)
        let cut = alpha_of(&a_cut_out_picture());
        assert_eq!(cut, 1, "a hard-edged picture is not read as a cut-out");
        // (a soft shadow blob, as the same texture's shadow half is: mostly half-alpha)
        let mut soft = image::RgbaImage::from_pixel(8, 8, image::Rgba([0, 0, 0, 0]));
        for (i, p) in soft.pixels_mut().enumerate() {
            *p = if i % 8 < 4 { image::Rgba([0, 0, 0, 0]) } else { image::Rgba([0, 0, 0, 120]) };
        }
        assert_eq!(alpha_of(&soft), 2, "a fading picture is not read as a fade");
        // (the same picture from its alpha bytes alone, which is how a decoded texture is read)
        let raw: Vec<u8> = a_cut_out_picture().pixels().flat_map(|p| p.0).collect();
        assert_eq!(alpha_of_pixels(raw.chunks_exact(4).map(|q| q[3])), cut);
    }

}
