//! Draws the app's icon, the two discs, at the sizes Windows asks for, into crates/eq-app/assets/rustyeq.ico:
//! `cargo run -p eq-draw --example icon`

use eq_draw::render_discs;
use tiny_skia::{Pixmap, PixmapPaint, Transform};

fn main() {
    let mut dir = ico::IconDir::new(ico::ResourceType::Icon);
    for size in [256u32, 64, 48, 32, 24, 16] {
        // the discs are drawn wide; the icon is square, so they are drawn at the icon's width and centred
        let discs = render_discs(0.62, 0.08, size, size * 92 / 132);
        let mut square = Pixmap::new(size, size).unwrap();
        square.draw_pixmap(0, ((size - discs.height()) / 2) as i32, discs.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        let (_, _, mut rgba) = eq_draw::to_bgra(square);
        rgba.chunks_exact_mut(4).for_each(|px| px.swap(0, 2)); // back to RGBA, alpha not multiplied in
        dir.add_entry(ico::IconDirEntry::encode(&ico::IconImage::from_rgba_data(size, size, rgba)).unwrap());
    }
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../eq-app/assets/rustyeq.ico");
    dir.write(std::fs::File::create(&path).unwrap()).unwrap();
    println!("wrote {}", path.display());
}
