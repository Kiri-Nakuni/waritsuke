//! フォントのデータ。
//!
//! フォントのバイト列の取得元は [`FontData`] だけにする。エンジンの解析済みのフォントのキャッシュも、
//! Qt の側の `QRawFont` も、ここから作る派生物である。

use std::fmt;
use std::sync::Arc;

/// フォントの識別子。フォントのファイルの中身の 128 bit のハッシュ。
///
/// 中身で決まるので、同じフォントを別の経路で読み込んでも同じ値になる。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct FontId(u128);

/// 32 桁の 16 進の文字列にする（JavaScript の数で 128 ビットを表せないため）。
#[cfg(any(feature = "serde", feature = "cache"))]
impl serde::Serialize for FontId {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&format!("{:032x}", self.0))
    }
}

impl FontId {
    /// 識別子の値（描画の側でフォントのキャッシュの鍵にする）。
    pub fn value(self) -> u128 {
        self.0
    }
}

/// フォントのファイルの中身（OpenType / TrueType）。
///
/// 数 MB のバイト列を、文書の複製・エンジン・描画の側で共有するため `Arc` で持つ。
/// フォントの集合（`.ttc`・`.otc`）では、何番目のフォントかを `index` で持つ。
/// 作るときに中身のハッシュを一度だけ求める。中身がフォントとして正しいかは、組版のときに確かめる。
#[derive(Clone)]
pub struct FontData {
    bytes: Arc<Vec<u8>>,
    index: u32,
    id: FontId,
}

impl FontData {
    /// 単体のフォント（または集合の最初のフォント）。
    pub fn new(bytes: Vec<u8>) -> FontData {
        FontData::with_index(bytes, 0)
    }

    /// フォントの集合の `index` 番目のフォント。
    pub fn with_index(bytes: Vec<u8>, index: u32) -> FontData {
        let mut h = xxhash_rust::xxh3::Xxh3::new();
        h.update(&bytes);
        h.update(&index.to_le_bytes());
        FontData { bytes: Arc::new(bytes), index, id: FontId(h.digest128()) }
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn index(&self) -> u32 {
        self.index
    }

    pub fn id(&self) -> FontId {
        self.id
    }

    /// 整形と字形の読み取りに使うフォントの表現。バイト列は複製せずに共有する。
    pub(crate) fn to_font(&self) -> Option<harfrust::Font> {
        let blob: Arc<dyn AsRef<[u8]> + Send + Sync> = self.bytes.clone();
        harfrust::Font::new(blob, self.index)
    }
}

/// 中身が同じなら等しい。
impl PartialEq for FontData {
    fn eq(&self, other: &FontData) -> bool {
        self.id == other.id
    }
}

impl Eq for FontData {}

impl fmt::Debug for FontData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FontData")
            .field("id", &self.id)
            .field("index", &self.index)
            .field("len", &self.bytes.len())
            .finish()
    }
}
