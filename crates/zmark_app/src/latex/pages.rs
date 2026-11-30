//! SyncTeX uses the upper-left corner of the physical sheet. PDF.js supplies
//! unrotated PDF points and a crop box, which can differ from the media box.
use std::path::Path;

#[cfg(target_os = "macos")]
pub(super) fn media_origin(path: &Path, page: usize) -> Option<(f64, f64)> {
    use objc2_core_foundation::CFURL;
    use objc2_core_graphics::{CGPDFBox, CGPDFDocument, CGPDFPage};
    let url = CFURL::from_file_path(path)?;
    let doc = CGPDFDocument::with_url(Some(&url))?;
    let page = CGPDFDocument::page(Some(&doc), page)?;
    let rect = CGPDFPage::box_rect(Some(&page), CGPDFBox::MediaBox);
    Some((rect.origin.x, rect.origin.y + rect.size.height))
}

#[cfg(not(target_os = "macos"))]
pub(super) fn media_origin(path: &Path, page: usize) -> Option<(f64, f64)> {
    use std::sync::atomic::AtomicBool;
    let page = page.to_string();
    let info = super::run(
        super::tool("pdfinfo")
            .ok()?
            .env("LC_ALL", "C")
            .args(["-f", &page, "-l", &page, "-box"])
            .arg(path),
        &AtomicBool::new(false),
    )
    .ok()?;
    let bounds = info
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(k, _)| k.ends_with("MediaBox"))?
        .1;
    let mut vals = bounds.split_whitespace();
    Some((vals.next()?.parse().ok()?, vals.nth(2)?.parse().ok()?))
}
