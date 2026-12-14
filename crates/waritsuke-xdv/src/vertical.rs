//! 縦書きのフォント（Identity-V）の字形の原点。

use read_fonts::types::GlyphId;
use read_fonts::{FontRef, TableProvider};
use waritsuke_core::{FontData, Sp};

/// 空白（U+0020）の字形。
pub(crate) fn space(font: &FontData) -> Option<u32> {
    let font = FontRef::from_index(font.bytes(), font.index()).ok()?;
    font.cmap().ok()?.map_codepoint(' ').map(|g| g.to_u32())
}

/// 字形の水平の原点（表示リストの位置）から、縦書きの原点（字の上端の中央）までの距離。x は右、y は上が正。
///
/// PDF に書かれる値と同じでないと字がずれるので、xdvipdfmx が `W2`・`DW2` に書く値の決め方に合わせる：
/// x は横の送り幅の半分。y は、`VORG` があればその値、`glyf` のフォントでは `vmtx` の上の空きと字形の上端の和、
/// どちらもなければ既定（CFF は 0.88 em、`glyf` は `OS/2` の `sTypoAscender`）。
pub(crate) struct Origins<'a> {
    font: FontRef<'a>,
    units: i64,
}

impl<'a> Origins<'a> {
    pub(crate) fn new(font: &'a FontData) -> Option<Origins<'a>> {
        let font = FontRef::from_index(font.bytes(), font.index()).ok()?;
        let units = i64::from(font.head().ok()?.units_per_em()).max(1);
        Some(Origins { font, units })
    }

    /// 字の大きさ `size` の字形 `id` の距離。
    pub(crate) fn of(&self, id: u32, size: Sp) -> (Sp, Sp) {
        let id = GlyphId::new(id);
        let width = self.font.hmtx().ok().and_then(|t| t.advance(id)).map_or(self.units, i64::from);
        let sp = |v: i64| Sp(v * size.0 / self.units);
        (Sp(width * size.0 / self.units / 2), self.top(id).map_or(Sp(size.0 * 88 / 100), sp))
    }

    /// 縦書き用の互換文字（U+FE10〜U+FE19・U+FE30〜U+FE48）の字形か。
    pub(crate) fn is_presentation_form(&self, id: u32) -> bool {
        let Ok(cmap) = self.font.cmap() else { return false };
        (0xFE10..=0xFE19u32).chain(0xFE30..=0xFE48).any(|c| cmap.map_codepoint(c).is_some_and(|g| g.to_u32() == id))
    }

    fn top(&self, id: GlyphId) -> Option<i64> {
        if let Ok(vorg) = self.font.vorg() {
            return Some(i64::from(vorg.vertical_origin_y(id)));
        }
        let glyf = self.font.glyf().ok()?;
        let outline = self.font.loca(None).ok()?.get_glyf(id, &glyf).ok()?;
        let bearing = self.font.vmtx().ok().and_then(|t| t.side_bearing(id));
        match (outline, bearing) {
            (Some(g), Some(b)) => Some(i64::from(b) + i64::from(g.y_max())),
            _ => Some(i64::from(self.font.os2().ok()?.s_typo_ascender())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 原点は、表にある値から決まる（フォントがなければ飛ばす）。
    #[test]
    fn origins() {
        const FONTS: &str = "/usr/local/texlive/2026/texmf-dist/fonts";
        let size = Sp(10 << 16);
        // 原ノ味（CFF、VORG は 0.88 em）と、IPAex（glyf、vmtx）の「一」。
        for (path, low, high) in [
            ("opentype/public/haranoaji/HaranoAjiMincho-Regular.otf", 0.88, 0.88),
            ("truetype/public/ipaex/ipaexm.ttf", 0.87, 0.89),
        ] {
            let Ok(bytes) = std::fs::read(format!("{FONTS}/{path}")) else { continue };
            let data = FontData::new(bytes);
            let origins = Origins::new(&data).unwrap();
            let id = |c: u32| origins.font.cmap().unwrap().map_codepoint(c).unwrap().to_u32();
            let (x, y) = origins.of(id('一' as u32), size);
            let em = |v: Sp| v.0 as f64 / size.0 as f64;
            assert!((em(x) - 0.5).abs() < 1e-4, "{path}: {x:?}");
            assert!((low - 1e-4..=high + 1e-4).contains(&em(y)), "{path}: {y:?}");
            assert!(
                origins.is_presentation_form(id(0xFE12)) && !origins.is_presentation_form(id('一' as u32)),
                "{path}"
            );
        }
    }
}
