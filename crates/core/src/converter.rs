//! Offline still-image conversion. Animated inputs use the first frame.
use flate2::{write::ZlibEncoder, Compression};
use image::{DynamicImage, ImageFormat, ImageReader, RgbaImage};
use std::fmt;
use std::fs::{self, File};
use std::io::{self, BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConvertTarget {
    Png,
    Jpeg,
    WebP,
    Bmp,
    Ico,
    Gif,
    Pdf,
}

impl ConvertTarget {
    pub const ALL: [Self; 7] = [Self::Png, Self::Jpeg, Self::WebP, Self::Bmp, Self::Ico, Self::Gif, Self::Pdf];

    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::WebP => "webp",
            Self::Bmp => "bmp",
            Self::Ico => "ico",
            Self::Gif => "gif",
            Self::Pdf => "pdf",
        }
    }
}

fn source_format(path: &Path) -> Option<ImageFormat> {
    ImageFormat::from_path(path).ok().filter(|f| matches!(f, ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP | ImageFormat::Bmp | ImageFormat::Ico | ImageFormat::Gif))
}

pub fn available_targets(path: &Path) -> Vec<ConvertTarget> {
    let Some(src) = source_format(path) else { return vec![] };
    ConvertTarget::ALL.into_iter().filter(|t| ImageFormat::from_extension(t.extension()) != Some(src)).collect()
}

#[derive(Debug)]
pub struct ConvertOutput {
    pub path: PathBuf,
    pub pages: usize,
}

#[derive(Debug)]
pub enum ConvertError {
    UnsupportedInput,
    EmptyInput,
    TooLarge,
    Io(io::Error),
    Image(image::ImageError),
}

impl From<io::Error> for ConvertError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}
impl From<image::ImageError> for ConvertError {
    fn from(err: image::ImageError) -> Self {
        Self::Image(err)
    }
}
impl fmt::Display for ConvertError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedInput => f.write_str("Unsupported image format"),
            Self::EmptyInput => f.write_str("No input images"),
            Self::TooLarge => f.write_str("Image or PDF exceeds conversion limits"),
            Self::Io(e) => e.fmt(f),
            Self::Image(e) => e.fmt(f),
        }
    }
}
impl std::error::Error for ConvertError {}

fn decode(path: &Path) -> Result<DynamicImage, ConvertError> {
    let format = source_format(path).ok_or(ConvertError::UnsupportedInput)?;
    let mut reader = ImageReader::open(path)?;
    reader.set_format(format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(32768);
    limits.max_image_height = Some(32768);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let decoder = reader.into_decoder()?;
    let (w, h) = image::ImageDecoder::dimensions(&decoder);
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 40_000_000 || image::ImageDecoder::total_bytes(&decoder) > 256 * 1024 * 1024 {
        return Err(ConvertError::TooLarge);
    }
    Ok(DynamicImage::from_decoder(decoder)?)
}

pub(crate) fn write_output(src: &Path, extension: &str, dir: Option<&Path>, pages: usize, encode: impl FnOnce(&mut BufWriter<File>) -> Result<(), ConvertError>) -> Result<ConvertOutput, ConvertError> {
    let stem = src.file_stem().ok_or(ConvertError::UnsupportedInput)?;
    let dir = dir.or_else(|| src.parent()).ok_or(ConvertError::UnsupportedInput)?;
    fs::create_dir_all(dir)?;
    for n in 0..10000 {
        let mut name = stem.to_os_string();
        name.push("_converted");
        if n != 0 {
            name.push(format!(" ({n})"));
        }
        name.push(".");
        name.push(extension);
        let path = dir.join(name);
        let file = match File::create_new(&path) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        };
        let mut writer = BufWriter::new(file);
        let result = encode(&mut writer).and_then(|_| Ok(writer.flush()?));
        drop(writer);
        if let Err(err) = result {
            // Only the incomplete file reserved by this call.
            let _ = fs::remove_file(&path);
            return Err(err);
        }
        return Ok(ConvertOutput { path, pages });
    }
    Err(io::Error::new(io::ErrorKind::AlreadyExists, "No free output name").into())
}

pub fn convert_file(src: &Path, target: ConvertTarget, output_dir: Option<&Path>) -> Result<ConvertOutput, ConvertError> {
    if target == ConvertTarget::Pdf {
        return images_to_pdf(&[src], output_dir);
    }
    let img = decode(src)?;
    let img = match target {
        ConvertTarget::Ico => {
            let scaled = img.resize(256, 256, image::imageops::FilterType::Lanczos3);
            let mut canvas = RgbaImage::new(256, 256);
            image::imageops::overlay(&mut canvas, &scaled.to_rgba8(), (256 - scaled.width()) as i64 / 2, (256 - scaled.height()) as i64 / 2);
            DynamicImage::ImageRgba8(canvas)
        }
        ConvertTarget::Jpeg => {
            let mut rgb = image::RgbImage::from_pixel(img.width(), img.height(), image::Rgb([255; 3]));
            for (pixel, rgba) in rgb.pixels_mut().zip(img.into_rgba8().pixels()) {
                let alpha = rgba[3] as u16;
                for (channel, value) in pixel.0.iter_mut().zip(rgba.0) {
                    *channel = ((value as u16 * alpha + 255 * (255 - alpha) + 127) / 255) as u8;
                }
            }
            DynamicImage::ImageRgb8(rgb)
        }
        ConvertTarget::Png => img,
        _ => DynamicImage::ImageRgba8(img.into_rgba8()),
    };
    let format = ImageFormat::from_extension(target.extension()).ok_or(ConvertError::UnsupportedInput)?;
    write_output(src, target.extension(), output_dir, 1, |out| Ok(img.write_to(out, format)?))
}

/// One losslessly compressed 8-bit RGB image per page, in input order.
/// The first path determines the suggested name and default destination.
pub fn images_to_pdf(sources: &[impl AsRef<Path>], output_dir: Option<&Path>) -> Result<ConvertOutput, ConvertError> {
    let first = sources.first().ok_or(ConvertError::EmptyInput)?.as_ref();
    write_output(first, ConvertTarget::Pdf.extension(), output_dir, sources.len(), |out| {
        let mut pdf = Pdf { out, offsets: vec![] };
        pdf.out.write_all(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")?;
        pdf.object()?;
        writeln!(pdf.out, "<< /Type /Catalog /Pages 2 0 R >>\nendobj")?;
        let mut pages = Vec::new();
        // Reserve object 2 for the page tree; page IDs depend on optional soft masks.
        pdf.offsets.push(0);
        for src in sources {
            let img = decode(src.as_ref())?;
            let (w, h) = (img.width(), img.height());
            let scale = (14400.0 / w.max(h) as f64).min(1.0);
            let size = format!("{:.4} {:.4}", w as f64 * scale, h as f64 * scale);
            let page = pdf.object()?;
            pages.push(page);
            writeln!(pdf.out, "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {size}] /Resources << /XObject << /Im {} 0 R >> >> /Contents {} 0 R >>\nendobj", page + 2, page + 1)?;
            pdf.object()?;
            let content = format!("q\n{} 0 0 {} 0 0 cm\n/Im Do\nQ\n", w as f64 * scale, h as f64 * scale);
            pdf.stream("", content.as_bytes())?;
            let mask = if img.color().has_alpha() {
                use image::GenericImageView;
                let alpha: Vec<u8> = img.pixels().map(|(_, _, p)| p[3]).collect();
                alpha.iter().any(|&a| a != 255).then_some(alpha)
            } else {
                None
            };
            let smask = if mask.is_some() { format!("/SMask {} 0 R", page + 3) } else { String::new() };
            pdf.image(w, h, "DeviceRGB", &smask, img.into_rgb8().as_raw())?;
            if let Some(alpha) = mask {
                pdf.image(w, h, "DeviceGray", "", &alpha)?;
            }
        }
        pdf.offsets[1] = pdf.out.stream_position()?;
        write!(pdf.out, "2 0 obj\n<< /Type /Pages /Count {} /Kids [", pages.len())?;
        for page in pages {
            write!(pdf.out, "{page} 0 R ")?;
        }
        writeln!(pdf.out, "] >>\nendobj")?;
        pdf.finish()
    })
}

struct Pdf<'a> {
    out: &'a mut BufWriter<File>,
    offsets: Vec<u64>,
}

impl Pdf<'_> {
    fn object(&mut self) -> io::Result<usize> {
        self.offsets.push(self.out.stream_position()?);
        let id = self.offsets.len();
        writeln!(self.out, "{id} 0 obj")?;
        Ok(id)
    }

    fn stream(&mut self, dict: &str, bytes: &[u8]) -> io::Result<()> {
        writeln!(self.out, "<< {dict} /Length {} >>\nstream", bytes.len())?;
        self.out.write_all(bytes)?;
        writeln!(self.out, "\nendstream\nendobj")
    }

    fn image(&mut self, w: u32, h: u32, space: &str, mask: &str, pixels: &[u8]) -> io::Result<()> {
        self.object()?;
        // Stream compressed pixels straight to disk, then fill in the byte count.
        write!(self.out, "<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /{space} /BitsPerComponent 8 /Filter /FlateDecode {mask} /Length ")?;
        let length_pos = self.out.stream_position()?;
        writeln!(self.out, "{:10} >>\nstream", 0)?;
        let start = self.out.stream_position()?;
        let mut encoder = ZlibEncoder::new(&mut *self.out, Compression::fast());
        encoder.write_all(pixels)?;
        encoder.finish()?;
        let end = self.out.stream_position()?;
        self.out.seek(SeekFrom::Start(length_pos))?;
        write!(self.out, "{:10}", end - start)?;
        self.out.seek(SeekFrom::Start(end))?;
        writeln!(self.out, "\nendstream\nendobj")
    }

    fn finish(self) -> Result<(), ConvertError> {
        let xref = self.out.stream_position()?;
        if xref > 9_999_999_999 {
            return Err(ConvertError::TooLarge);
        }
        let size = self.offsets.len() + 1;
        writeln!(self.out, "xref\n0 {size}\n0000000000 65535 f ")?;
        for offset in self.offsets {
            writeln!(self.out, "{offset:010} 00000 n ")?;
        }
        writeln!(self.out, "trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF")?;
        Ok(())
    }
}
