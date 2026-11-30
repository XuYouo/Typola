//! Rasterize just the requested page. The PDF itself remains available for export.
use std::{io, path::Path, sync::Arc};

pub struct Page {
    pub image: Arc<gpui::RenderImage>,
    pub number: usize,
    pub count: usize,
}

pub fn render_page(path: &Path, requested: usize) -> io::Result<Page> {
    let (pixels, number, count) = raster(path, requested)?;
    Ok(Page {
        image: Arc::new(gpui::RenderImage::new(vec![image::Frame::new(pixels)])),
        number,
        count,
    })
}

#[cfg(target_os = "macos")]
fn raster(path: &Path, requested: usize) -> io::Result<(image::RgbaImage, usize, usize)> {
    use objc2_core_foundation::{CGPoint, CGRect, CGSize, CFURL};
    use objc2_core_graphics::{
        CGBitmapContextCreate, CGColorSpace, CGContext, CGImageAlphaInfo, CGImageByteOrderInfo,
        CGPDFBox, CGPDFDocument, CGPDFPage,
    };

    let url = CFURL::from_file_path(path).ok_or_else(|| io::Error::other("Invalid PDF path"))?;
    let doc =
        CGPDFDocument::with_url(Some(&url)).ok_or_else(|| io::Error::other("Cannot read PDF"))?;
    let count = CGPDFDocument::number_of_pages(Some(&doc));
    if count == 0 {
        return Err(io::Error::other("PDF contains no pages"));
    }
    let number = requested.clamp(1, count);
    let page = CGPDFDocument::page(Some(&doc), number)
        .ok_or_else(|| io::Error::other("Cannot read PDF page"))?;
    let crop = CGPDFBox::CropBox;
    let mut size = CGPDFPage::box_rect(Some(&page), crop).size;
    if CGPDFPage::rotation_angle(Some(&page)).rem_euclid(180) == 90 {
        std::mem::swap(&mut size.width, &mut size.height);
    }
    if !size.width.is_finite()
        || !size.height.is_finite()
        || size.width <= 0.0
        || size.height <= 0.0
    {
        return Err(io::Error::other("Invalid PDF page dimensions"));
    }
    let scale = 2000.0 / size.width.max(size.height);
    let width = (size.width * scale).round().clamp(1.0, 2000.0) as u32;
    let height = (size.height * scale).round().clamp(1.0, 2000.0) as u32;
    let bounds = CGRect::new(
        CGPoint::new(0.0, 0.0),
        CGSize::new(f64::from(width), f64::from(height)),
    );
    let space = CGColorSpace::new_device_rgb()
        .ok_or_else(|| io::Error::other("Cannot create RGB color space"))?;
    let mut pixels = image::RgbaImage::from_pixel(width, height, image::Rgba([255; 4]));
    // Core Graphics borrows the BGRA allocation exclusively until ctx is dropped.
    let ctx = unsafe {
        CGBitmapContextCreate(
            pixels.as_mut_ptr().cast(),
            width as usize,
            height as usize,
            8,
            width as usize * 4,
            Some(&space),
            CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0,
        )
    }
    .ok_or_else(|| io::Error::other("Cannot create PDF drawing surface"))?;
    CGContext::concat_ctm(
        Some(&ctx),
        CGPDFPage::drawing_transform(Some(&page), crop, bounds, 0, true),
    );
    CGContext::draw_pdf_page(Some(&ctx), Some(&page));
    drop(ctx);
    Ok((pixels, number, count))
}

#[cfg(not(target_os = "macos"))]
fn raster(path: &Path, requested: usize) -> io::Result<(image::RgbaImage, usize, usize)> {
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let info = super::run(
        super::tool("pdfinfo")?.env("LC_ALL", "C").arg(path),
        &cancel,
    )?;
    let count = info
        .lines()
        .find_map(|l| l.strip_prefix("Pages:")?.trim().parse::<usize>().ok())
        .filter(|n| *n > 0)
        .ok_or_else(|| io::Error::other("Cannot read PDF page count"))?;
    let number = requested.clamp(1, count);
    let dest = tempfile::tempdir()?;
    super::run(
        super::tool("pdftoppm")?
            .args([
                "-f",
                &number.to_string(),
                "-l",
                &number.to_string(),
                "-singlefile",
                "-scale-to",
                "2000",
                "-cropbox",
                "-png",
            ])
            .arg(path)
            .arg(dest.path().join("page")),
        &cancel,
    )?;
    let mut pixels = image::open(dest.path().join("page.png"))
        .map_err(io::Error::other)?
        .into_rgba8();
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Ok((pixels, number, count))
}
