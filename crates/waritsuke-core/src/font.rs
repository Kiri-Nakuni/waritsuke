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

/// フォントのファイルの中身（OpenType / TrueType）。
///
/// 数 MB のバイト列を、文書の複製・エンジン・描画の側で共有するため `Arc` で持つ。
/// 作るときに中身のハッシュを一度だけ求める。中身がフォントとして正しいかは、組版のときに確かめる。
#[derive(Clone)]
pub struct FontData {
    bytes: Arc<[u8]>,
    id: FontId,
}

impl FontData {
    pub fn new(bytes: impl Into<Arc<[u8]>>) -> FontData {
        let bytes = bytes.into();
        let id = FontId(xxhash_rust::xxh3::xxh3_128(&bytes));
        FontData { bytes, id }
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn id(&self) -> FontId {
        self.id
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
        f.debug_struct("FontData").field("id", &self.id).field("len", &self.bytes.len()).finish()
    }
}
