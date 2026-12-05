//! システムのフォントの一覧（[`fontdb::Database`]）をファイルに書き、読み戻す。
//!
//! 一覧を作るにはシステムのフォントのファイルを全部開く（数千書体で、OS のファイルのキャッシュがなければ
//! 秒の単位）。書いた一覧は、名前で引くのに要る値（パス、集合の中の番号、ファミリー名、PostScript 名、
//! 太さ・形・幅）だけを持ち、フォントの中身は持たない。
//!
//! 形式は行の並びの文字列（UTF-8）。1 行目は版、続く行はタブ区切り（下の ` → `）で：
//! - `D → <更新時刻> → <パス>`：フォントのあるフォルダ。
//! - `F → <更新時刻> → <番号> → <太さ> → <形> → <幅> → <PostScript 名> → <ファミリー名（U+001F 区切り）> → <パス>`
//!
//! 読むときに、フォルダとファイルの更新時刻が書いたときと違えば（フォントが足された・消された・変わった）、
//! 一覧は古いとして使わない。見るフォルダは、フォントのあるフォルダと、その上の名前に「font」を含む
//! フォルダ（`/usr/share/fonts` など）。それより上に新しいフォントのフォルダが足されても気づかない。タブ・改行を含むパスや名前の書体は書かない（読んだ一覧からは引けない）。

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use fontdb::{Database, FaceInfo, Language, Source, Stretch, Style, Weight};

/// 形式の版。形式を変えたら上げる（古い版のファイルは読まない）。
const VERSION: &str = "waritsuke-font-index 1";

/// `db` の一覧を `path` に書く。
pub(crate) fn write(db: &Database, path: &Path) -> io::Result<()> {
    let mut out = String::from(VERSION);
    out.push('\n');
    let mut dirs = BTreeMap::new();
    let plain = |s: &str| !s.contains(['\t', '\n', '\r', '\u{1f}']);
    for face in db.faces() {
        let Source::File(file) = &face.source else { continue };
        let (Some(file_s), Some(time)) = (file.to_str(), mtime(file)) else { continue };
        let families: Vec<&str> = face.families.iter().map(|(f, _)| f.as_str()).collect();
        if !plain(file_s) || !plain(&face.post_script_name) || !families.iter().all(|f| plain(f)) {
            continue;
        }
        // フォントのあるフォルダと、その上の、名前に「font」を含むフォルダ（新しいフォルダが足されたことを、
        // 上のフォルダの更新時刻で知るため）。
        for (k, dir) in file.ancestors().skip(1).enumerate() {
            let named = dir.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.to_lowercase().contains("font"));
            if k > 0 && !named {
                break;
            }
            dirs.entry(dir.to_path_buf()).or_insert_with(|| mtime(dir));
        }
        out.push_str(&format!(
            "F\t{time}\t{}\t{}\t{}\t{}\t{}\t{}\t{file_s}\n",
            face.index,
            face.weight.0,
            style_code(face.style),
            face.stretch.to_number(),
            face.post_script_name,
            families.join("\u{1f}"),
        ));
    }
    for (dir, time) in dirs {
        if let (Some(d), Some(t)) = (dir.to_str(), time)
            && plain(d)
        {
            out.push_str(&format!("D\t{t}\t{d}\n"));
        }
    }
    std::fs::write(path, out)
}

/// `path` の一覧を読む。版が違うか、フォルダ・ファイルの更新時刻が変わっていれば `None`。
pub(crate) fn read(path: &Path) -> io::Result<Option<Database>> {
    let text = std::fs::read_to_string(path)?;
    let mut lines = text.lines();
    if lines.next() != Some(VERSION) {
        return Ok(None);
    }
    let mut db = Database::new();
    for line in lines {
        let fields: Vec<&str> = line.split('\t').collect();
        let fresh = |time: &str, p: &Path| mtime(p).map(|t| t.to_string()).as_deref() == Some(time);
        match fields.as_slice() {
            ["D", time, dir] => {
                if !fresh(time, Path::new(dir)) {
                    return Ok(None);
                }
            }
            ["F", time, index, weight, style, stretch, ps, families, file] => {
                let file = PathBuf::from(file);
                if !fresh(time, &file) {
                    return Ok(None);
                }
                let bad =
                    || io::Error::new(io::ErrorKind::InvalidData, format!("フォントの一覧の行を読めない：{line}"));
                let num = |s: &str| s.parse::<u16>().map_err(|_| bad());
                db.push_face_info(FaceInfo {
                    id: fontdb::ID::dummy(),
                    source: Source::File(file),
                    index: index.parse().map_err(|_| bad())?,
                    families: families
                        .split('\u{1f}')
                        .map(|f| (f.to_owned(), Language::English_UnitedStates))
                        .collect(),
                    post_script_name: (*ps).to_owned(),
                    style: style_of(style).ok_or_else(bad)?,
                    weight: Weight(num(weight)?),
                    stretch: stretch_of(num(stretch)?).ok_or_else(bad)?,
                    monospaced: false,
                });
            }
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("フォントの一覧の行を読めない：{line}"),
                ));
            }
        }
    }
    Ok(Some(db))
}

/// 更新時刻（UNIX 時刻のナノ秒）。読めなければ `None`。
fn mtime(p: &Path) -> Option<u128> {
    Some(std::fs::metadata(p).ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos())
}

fn style_code(s: Style) -> &'static str {
    match s {
        Style::Normal => "normal",
        Style::Italic => "italic",
        Style::Oblique => "oblique",
    }
}

fn style_of(s: &str) -> Option<Style> {
    Some(match s {
        "normal" => Style::Normal,
        "italic" => Style::Italic,
        "oblique" => Style::Oblique,
        _ => return None,
    })
}

fn stretch_of(n: u16) -> Option<Stretch> {
    Some(match n {
        1 => Stretch::UltraCondensed,
        2 => Stretch::ExtraCondensed,
        3 => Stretch::Condensed,
        4 => Stretch::SemiCondensed,
        5 => Stretch::Normal,
        6 => Stretch::SemiExpanded,
        7 => Stretch::Expanded,
        8 => Stretch::ExtraExpanded,
        9 => Stretch::UltraExpanded,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 書いた一覧を読み戻すと同じ書体が引ける。フォントのファイルが変われば、読んだ一覧は古い（`None`）。
    #[test]
    fn round_trip_and_staleness() {
        let tl = "/usr/local/texlive/2026/texmf-dist/fonts/opentype/public";
        let src = std::env::var("WARITSUKE_TEST_LATIN_FONT")
            .unwrap_or_else(|_| format!("{tl}/tex-gyre/texgyretermes-regular.otf"));
        let Ok(bytes) = std::fs::read(&src) else {
            eprintln!("フォントがないので飛ばす：{src}");
            return;
        };
        let dir = std::env::temp_dir().join(format!("waritsuke-font-index-{}", std::process::id()));
        let fonts = dir.join("fonts");
        std::fs::create_dir_all(&fonts).unwrap();
        let file = fonts.join("a.otf");
        std::fs::write(&file, &bytes).unwrap();
        let mut db = Database::new();
        db.load_font_file(&file).unwrap();
        // 一覧は見張るフォルダの外に置く（置くとフォルダの更新時刻が変わる）。
        let index = std::env::temp_dir().join(format!("waritsuke-font-index-{}.txt", std::process::id()));
        write(&db, &index).unwrap();
        let back = read(&index).unwrap().expect("新しい一覧");
        let key = |db: &Database| {
            db.faces()
                .map(|f| {
                    (
                        f.families.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>(),
                        f.post_script_name.clone(),
                        f.weight,
                        f.style,
                        f.stretch,
                        f.index,
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(key(&back), key(&db));
        assert!(!key(&back).is_empty());
        // ファイルを書き直す（更新時刻が変わる）。
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&file, &bytes).unwrap();
        assert!(read(&index).unwrap().is_none());
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::remove_file(&index).unwrap();
    }
}
