/// 書き出しの指定（[`crate::write_with`]）。
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Options {
    /// ページを送る方向。`None` なら閲覧のソフトに任せる（ほかの欄も同じ。ふつうは左から右）。
    ///
    /// 右から左にすると、PDFium（Chrome など）は文字列も右から左の言語とみなし、コピーした文の句読点の前後が
    /// 入れ替わる。
    pub direction: Option<PageDirection>,
    /// 開いたときのページの並べ方。
    pub page_layout: Option<PageLayout>,
    /// 開いたときの画面。
    pub page_mode: Option<PageMode>,
    /// 開いたときのページと倍率。
    pub open: Option<Open>,
    /// 縦組のページで、文字列を読む順の見えない行として別に置く。既定は `true`。
    ///
    /// Okular など poppler を使うソフトは、字の位置から横書きとして並べ直すので、縦組の行をまたいで読む。この行が
    /// あれば、ページの全体をコピーしたときに原稿の順になる。代わりに、見えている字には空の文字列（ActualText）を
    /// 付けるので、それに従うソフトでは字を選んでもコピーできないことがある。poppler では、選択と検索の印も字の
    /// 上に出ない。
    pub poppler_text: bool,
}

/// ページを送る方向（PDF の `ViewerPreferences` の `Direction`）。見開きの並べ方にも使われる。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageDirection {
    /// 左から右（左綴じ、横組）。
    LeftToRight,
    /// 右から左（右綴じ、縦組）。
    RightToLeft,
}

/// ページの並べ方（PDF の `PageLayout`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageLayout {
    /// 一ページずつ。
    Single,
    /// 一列に続けて。
    Continuous,
    /// 見開きずつ。`cover` なら 1 ページ目を単独にする。
    Spread { cover: bool },
    /// 見開きを続けて。`cover` なら 1 ページ目を単独にする。
    ContinuousSpread { cover: bool },
}

/// 開いたときの画面（PDF の `PageMode`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageMode {
    /// 本文だけ（しおり・縮小表示の欄を出さない）。
    Page,
    /// ページの縮小表示の欄を出す。
    Thumbnails,
    /// 全画面。
    FullScreen,
}

/// 開いたときのページと倍率（PDF の `OpenAction`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Open {
    /// ページの番号（0 から）。文書のページ数を超えれば最後のページ。
    pub page: usize,
    pub zoom: Zoom,
}

/// 倍率。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zoom {
    /// ページの全体を窓に収める。
    FitPage,
    /// ページの幅を窓に合わせる。
    FitWidth,
    /// 百分率（100 が原寸）。
    Percent(u32),
}

impl Default for Options {
    fn default() -> Options {
        Options { direction: None, page_layout: None, page_mode: None, open: None, poppler_text: true }
    }
}

impl Options {
    /// 文書のカタログに足す項目の special。指定がなければ `None`。
    pub(crate) fn docview(&self, pages: usize) -> Option<String> {
        let mut entries = Vec::new();
        if let Some(l) = self.page_layout {
            let name = match l {
                PageLayout::Single => "SinglePage",
                PageLayout::Continuous => "OneColumn",
                PageLayout::Spread { cover: false } => "TwoPageLeft",
                PageLayout::Spread { cover: true } => "TwoPageRight",
                PageLayout::ContinuousSpread { cover: false } => "TwoColumnLeft",
                PageLayout::ContinuousSpread { cover: true } => "TwoColumnRight",
            };
            entries.push(format!("/PageLayout /{name}"));
        }
        if let Some(m) = self.page_mode {
            let name = match m {
                PageMode::Page => "UseNone",
                PageMode::Thumbnails => "UseThumbs",
                PageMode::FullScreen => "FullScreen",
            };
            entries.push(format!("/PageMode /{name}"));
        }
        if let Some(d) = self.direction {
            let name = match d {
                PageDirection::LeftToRight => "L2R",
                PageDirection::RightToLeft => "R2L",
            };
            entries.push(format!("/ViewerPreferences << /Direction /{name} >>"));
        }
        if let Some(o) = self.open {
            let page = o.page.min(pages.saturating_sub(1)) + 1;
            let fit = match o.zoom {
                Zoom::FitPage => "/Fit".to_owned(),
                Zoom::FitWidth => "/FitH null".to_owned(),
                Zoom::Percent(p) => format!("/XYZ null null {}", crate::num(f64::from(p) / 100.0)),
            };
            entries.push(format!("/OpenAction [@page{page} {fit}]"));
        }
        (!entries.is_empty()).then(|| format!("pdf:docview << {} >>", entries.join(" ")))
    }
}
