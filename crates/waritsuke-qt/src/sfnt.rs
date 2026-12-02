//! フォントの集合（`.ttc`・`.otc`）から一つのフォントを取り出し、単体のフォントのバイト列にする。
//!
//! `QRawFont` はバイト列から集合の最初のフォントしか読めないので、描画の側でこれを使う。表（table）の中身は
//! そのまま写し、表の位置だけを書き換える。

use std::borrow::Cow;

/// `index` 番目のフォントを単体のフォントにする。集合でなければ（`index` が 0 なら）そのまま返す。
/// 形が壊れていれば `None`。
pub fn single_face(bytes: &[u8], index: u32) -> Option<Cow<'_, [u8]>> {
    let be32 = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    let be16 = |at: usize| bytes.get(at..at + 2).map(|b| u16::from_be_bytes([b[0], b[1]]));
    if bytes.get(0..4) != Some(b"ttcf") {
        return (index == 0).then_some(Cow::Borrowed(bytes));
    }
    let count = be32(8)?;
    if index >= count {
        return None;
    }
    let face = be32(12 + 4 * index as usize)? as usize;
    let tables = be16(face + 4)? as usize;
    let header_len = 12 + 16 * tables;
    let mut out = Vec::with_capacity(header_len);
    out.extend_from_slice(bytes.get(face..face + 12)?);
    let mut body = Vec::new();
    for t in 0..tables {
        let rec = face + 12 + 16 * t;
        let (offset, length) = (be32(rec + 8)? as usize, be32(rec + 12)? as usize);
        let data = bytes.get(offset..offset + length)?;
        let new_offset = (header_len + body.len()) as u32;
        out.extend_from_slice(bytes.get(rec..rec + 8)?); // タグとチェックサム
        out.extend_from_slice(&new_offset.to_be_bytes());
        out.extend_from_slice(&(length as u32).to_be_bytes());
        body.extend_from_slice(data);
        while body.len() % 4 != 0 {
            body.push(0);
        }
    }
    out.extend_from_slice(&body);
    Some(Cow::Owned(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_face_from_collection() {
        let Ok(bytes) = std::fs::read("/usr/share/fonts/opentype/noto/NotoSerifCJK-Regular.ttc") else { return };
        for index in [0, 1] {
            let single = single_face(&bytes, index).unwrap();
            assert_ne!(&single[0..4], b"ttcf");
            // 単体のフォントとして読め、集合の index 番目と同じ字形の数を持つ。
            let a = read_fonts::FontRef::from_index(&bytes, index).unwrap();
            let b = read_fonts::FontRef::new(&single).unwrap();
            use read_fonts::TableProvider;
            assert_eq!(a.maxp().unwrap().num_glyphs(), b.maxp().unwrap().num_glyphs());
            assert_eq!(a.head().unwrap().units_per_em(), b.head().unwrap().units_per_em());
        }
    }
}
