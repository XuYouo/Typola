//! Imported wallpapers are bounded local copies; processing never runs on the UI thread.
use gpui::{prelude::*, *};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};
use std::{
    io::{Cursor, Read, Write},
    path::Path,
    sync::Arc,
};
use zmark_core::config::{WallpaperEntry, WallpaperStyle};

fn decode(path: &Path) -> Result<DynamicImage, String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(32 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 32 * 1024 * 1024 {
        return Err("wallpaper_size_error".into());
    }
    let format = image::guess_format(&bytes).map_err(|e| e.to_string())?;
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP | ImageFormat::Gif
    ) {
        return Err("wallpaper_format_error".into());
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    if u64::from(decoder.dimensions().0) * u64::from(decoder.dimensions().1) > 40_000_000 {
        return Err("wallpaper_dimensions_error".into());
    }
    let orientation = decoder.orientation().map_err(|e| e.to_string())?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    image.apply_orientation(orientation);
    Ok(image.thumbnail(2048, 2048))
}

fn write_copy(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if path.is_file() {
        return Ok(());
    }
    let mut file =
        tempfile::NamedTempFile::new_in(path.parent().unwrap()).map_err(|e| e.to_string())?;
    file.write_all(bytes).map_err(|e| e.to_string())?;
    file.as_file().sync_all().map_err(|e| e.to_string())?;
    match file.persist_noclobber(path) {
        Ok(_) => Ok(()),
        Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn import(path: &Path, directory: &Path) -> Result<WallpaperEntry, String> {
    let image = decode(path)?;
    let mut png = Cursor::new(Vec::new());
    image
        .write_to(&mut png, ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    let hash = hex::encode(ring::digest::digest(&ring::digest::SHA256, png.get_ref()));
    std::fs::create_dir_all(directory).map_err(|e| e.to_string())?;
    let target = directory.join(format!("{hash}.png"));
    write_copy(&target, png.get_ref())?;
    let mut thumb = Cursor::new(Vec::new());
    image
        .thumbnail(240, 160)
        .write_to(&mut thumb, ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    write_copy(&target.with_extension("thumb.png"), thumb.get_ref())?;
    Ok(WallpaperEntry {
        path: target,
        name: path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
    })
}

pub struct WallpaperView {
    style: WallpaperStyle,
    background: Hsla,
    corner_radius: f32,
    image: Option<Arc<RenderImage>>,
    retired: Vec<Arc<RenderImage>>,
    task: Option<Task<()>>,
    pub error: Option<String>,
}
impl WallpaperView {
    pub fn release_retired(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for image in self.retired.drain(..) {
            cx.drop_image(image, Some(window));
        }
    }
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.on_release(|this, cx| {
            if let Some(image) = this.image.take() {
                cx.drop_image(image, None);
            }
            for image in this.retired.drain(..) {
                cx.drop_image(image, None);
            }
        })
        .detach();
        Self {
            style: WallpaperStyle::default(),
            background: transparent_black(),
            corner_radius: 0.0,
            image: None,
            retired: Vec::new(),
            task: None,
            error: None,
        }
    }
    pub fn set_corner_radius(&mut self, radius: f32, cx: &mut Context<Self>) {
        if self.corner_radius != radius {
            self.corner_radius = radius;
            cx.notify();
        }
    }

    pub fn configure(&mut self, style: WallpaperStyle, background: Hsla, cx: &mut Context<Self>) {
        let reload = self.style.path != style.path || self.style.blur != style.blur;
        if self.style == style && self.background == background {
            return;
        }
        let changed_path = self.style.path != style.path;
        self.style = style.clone();
        self.background = background;
        if reload {
            self.task = None;
            self.error = None;
            if changed_path {
                if let Some(old) = self.image.take() {
                    self.retired.push(old);
                }
            }
            if let Some(path) = style.path.clone() {
                self.task = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(100))
                        .await;
                    let result = cx
                        .background_executor()
                        .spawn(async move {
                            let image = decode(&path)?;
                            let mut pixels = if style.blur > 0.0 {
                                image.fast_blur(style.blur).into_rgba8()
                            } else {
                                image.into_rgba8()
                            };
                            for pixel in pixels.pixels_mut() {
                                pixel.0.swap(0, 2);
                            }
                            Ok::<_, String>(Arc::new(RenderImage::new(vec![image::Frame::new(
                                pixels,
                            )])))
                        })
                        .await;
                    _ = this.update(cx, |this, cx| {
                        match result {
                            Ok(image) => {
                                if let Some(old) = this.image.replace(image) {
                                    this.retired.push(old);
                                }
                            }
                            Err(error) => {
                                this.error = Some(format!("wallpaper_load_error:{error}"))
                            }
                        }
                        cx.notify();
                    });
                }));
            }
        }
        cx.notify();
    }
}
impl Render for WallpaperView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.release_retired(window, cx);
        div()
            .size_full()
            .overflow_hidden()
            .rounded(px(self.corner_radius))
            .bg(self.background)
            .when_some(self.image.clone(), |el, image| {
                el.child(
                    img(image)
                        .size_full()
                        .rounded(px(self.corner_radius))
                        .object_fit(ObjectFit::Cover)
                        .opacity(1.0 - self.style.transparency / 100.0),
                )
            })
    }
}
