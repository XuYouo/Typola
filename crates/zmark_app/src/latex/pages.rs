//! Rasterize just the requested page. The PDF itself remains available for export.
use std::{io, path::Path, sync::Arc};

/// Page coordinates in PDF points, before display rotation. SyncTeX measures
/// from the upper left of the media box; PDFKit uses the PDF coordinate system.
#[derive(Clone, Copy)]
pub struct Geometry {
    media: [f64; 4],
    crop: [f64; 4],
    rotation: i32,
}

impl Geometry {
    pub fn sync_point(self, u: f64, v: f64) -> (f64, f64) {
        let (u, v) = match self.rotation.rem_euclid(360) {
            90 => (v, 1.0 - u),
            180 => (1.0 - u, 1.0 - v),
            270 => (1.0 - v, u),
            _ => (u, v),
        };
        (
            self.crop[0] - self.media[0] + u * (self.crop[2] - self.crop[0]),
            self.media[3] - self.crop[3] + v * (self.crop[3] - self.crop[1]),
        )
    }

    pub fn display_point(self, x: f64, y: f64) -> (f64, f64) {
        let u = (x + self.media[0] - self.crop[0]) / (self.crop[2] - self.crop[0]);
        let v = (y - self.media[3] + self.crop[3]) / (self.crop[3] - self.crop[1]);
        match self.rotation.rem_euclid(360) {
            90 => (1.0 - v, u),
            180 => (1.0 - u, 1.0 - v),
            270 => (v, 1.0 - u),
            _ => (u, v),
        }
    }

    #[cfg(not(target_os = "macos"))]
    pub fn display_media_point(self, x: f64, y: f64) -> (f64, f64) {
        let w = self.media[2] - self.media[0];
        let h = self.media[3] - self.media[1];
        match self.rotation.rem_euclid(360) {
            90 => (h - y, x),
            180 => (w - x, h - y),
            270 => (y, w - x),
            _ => (x, y),
        }
    }

    #[cfg(target_os = "macos")]
    pub fn pdf_point(self, x: f64, y: f64) -> (f64, f64) {
        (self.media[0] + x, self.media[3] - y)
    }
}

pub struct Page {
    pub geometry: Geometry,
    pub image: Arc<gpui::RenderImage>,
    pub number: usize,
    pub count: usize,
}

pub fn render_page(path: &Path, requested: usize) -> io::Result<Page> {
    let (pixels, number, count, geometry) = raster(path, requested)?;
    Ok(Page {
        geometry,
        image: Arc::new(gpui::RenderImage::new(vec![image::Frame::new(pixels)])),
        number,
        count,
    })
}

#[cfg(target_os = "macos")]
fn raster(path: &Path, requested: usize) -> io::Result<(image::RgbaImage, usize, usize, Geometry)> {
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
    let crop_rect = CGPDFPage::box_rect(Some(&page), crop);
    let edges = |r: CGRect| {
        [
            r.origin.x,
            r.origin.y,
            r.origin.x + r.size.width,
            r.origin.y + r.size.height,
        ]
    };
    let geometry = Geometry {
        media: edges(CGPDFPage::box_rect(Some(&page), CGPDFBox::MediaBox)),
        crop: edges(crop_rect),
        rotation: CGPDFPage::rotation_angle(Some(&page)),
    };
    let mut size = crop_rect.size;
    if geometry.rotation.rem_euclid(180) == 90 {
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
    Ok((pixels, number, count, geometry))
}

#[cfg(not(target_os = "macos"))]
fn raster(path: &Path, requested: usize) -> io::Result<(image::RgbaImage, usize, usize, Geometry)> {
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
    let info = super::run(
        super::tool("pdfinfo")?
            .env("LC_ALL", "C")
            .args(["-box", "-f", &number.to_string(), "-l", &number.to_string()])
            .arg(path),
        &cancel,
    )?;
    let field = |name: &str| {
        info.lines()
            .filter_map(|line| line.split_once(':'))
            .find_map(|(key, value)| key.ends_with(name).then_some(value.trim()))
    };
    let bbox = |name: &str| -> io::Result<[f64; 4]> {
        field(name)
            .unwrap_or("")
            .split_whitespace()
            .filter_map(|v| v.parse().ok())
            .collect::<Vec<f64>>()
            .try_into()
            .map_err(|_| io::Error::other("Invalid PDF page box"))
    };
    let geometry = Geometry {
        media: bbox("MediaBox")?,
        crop: bbox("CropBox")?,
        rotation: field("rot").and_then(|v| v.parse().ok()).unwrap_or(0),
    };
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
    Ok((pixels, number, count, geometry))
}
