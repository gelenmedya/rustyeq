//! From a drawn pixmap to an image GPUI shows.

use std::sync::Arc;

use gpui_kit::RenderImage;

/// A drawn layer as an image GPUI can show. Each call makes a new image; drop the one it replaces (`Layer` does).
pub fn to_image(p: tiny_skia::Pixmap) -> Arc<RenderImage> {
    let (w, h, data) = eq_draw::to_bgra(p);
    let buf = image::RgbaImage::from_raw(w, h, data).expect("a pixmap's bytes fill an image of its size");
    Arc::new(RenderImage::new(vec![image::Frame::new(buf)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pixmap_becomes_a_frame_of_the_same_size() {
        let image = to_image(tiny_skia::Pixmap::new(3, 2).unwrap());
        assert_eq!((image.size(0).width.0, image.size(0).height.0), (3, 2));
    }
}
