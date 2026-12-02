//! 確認用：字の墨の枠（フォントの単位、y は上向き）を出す。`inkbox <フォント> <字…>`
use read_fonts::model::glyph::outline::{ControlBoundsSink, DrawMemory, DrawOptions};
use read_fonts::types::GlyphId;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let font = read_fonts::model::Font::new(std::fs::read(&args[1]).unwrap(), 0).unwrap();
    println!("upem {}", font.units_per_em());
    for c in args[2].chars() {
        let gid = font.charmap().map_unicode(c).unwrap_or(GlyphId::new(0));
        let mut sink = ControlBoundsSink::new();
        if let Some(g) = font.outline_glyphs().get(gid) {
            let _ = g.draw(&DrawOptions::new(), DrawMemory::default(), &mut sink);
        }
        println!("{c} {:?}", sink.bounding_box());
    }
}
