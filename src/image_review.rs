//! Explicit, single-image inspection. Never resolve an attachment path or URL.
use crate::{adapter, Detail, Format, Library, Scan, ToolBlock, Tools, STORES};
use anyhow::{bail, ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use image::{DynamicImage, GenericImageView, ImageDecoder, ImageFormat, ImageReader, Limits};
use serde::Serialize;
use std::io::Cursor;

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ImageStatus {
    Original,
    Embedded,
    Attached,
    Omitted,
}

#[derive(Serialize)]
pub struct ImageReview {
    pub record: usize,
    pub tool: bool,
    pub mime: String,
    pub width: u32,
    pub height: u32,
    pub bytes: usize,
    pub status: ImageStatus,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub resume_limited: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
}

fn target_format(to: &str) -> Result<Format> {
    if let Some(store) = STORES.iter().find(|s| s.name() == to) {
        return Ok(store.writer().context("invalid_target")?.format());
    }
    Ok(adapter(to)
        .map_err(|_| anyhow::anyhow!("invalid_target"))?
        .format())
}

impl crate::Preview {
    pub fn excluded_images(&self) -> &[usize] {
        &self.excluded
    }

    pub fn excluding_all(self) -> Result<Self> {
        let count = self
            .chat
            .messages
            .iter()
            .map(crate::Message::image_count)
            .sum::<usize>();
        self.excluding(&(1..=count).collect::<Vec<_>>())
    }

    // Keep the source intact for privacy hits and image numbering. Apply the
    // same validated, canonical list only when projecting for a destination.
    pub fn excluding(self, numbers: &[usize]) -> Result<Self> {
        ensure!(
            self.excluded.is_empty() && self.hidden_records == 0,
            "Image selection already applied"
        );
        if numbers.is_empty() {
            return Ok(self);
        }
        let mut excluded = numbers.to_vec();
        excluded.sort_unstable();
        let count = self
            .chat
            .messages
            .iter()
            .map(crate::Message::image_count)
            .sum::<usize>();
        ensure!(
            excluded[0] > 0
                && excluded.last().is_some_and(|&n| n <= count)
                && excluded.windows(2).all(|w| w[0] < w[1]),
            "Invalid or duplicate image number"
        );
        self.project_selection(excluded)
    }

    pub(crate) fn project_selection(mut self, excluded: Vec<usize>) -> Result<Self> {
        for writer in STORES.iter().filter_map(|s| s.writer()) {
            if !writer.starts_with_user(&self.chat, &excluded) {
                self.targets.retain(|&to| to != writer.name());
                self.preservation.remove(writer.name());
            }
        }
        if self.targets.is_empty() && self.blocked.is_none() {
            self.blocked = Some("missing_target");
        }
        let modes = self.chat.tool_modes();
        for (to, report) in self.preservation.iter_mut() {
            *report = self
                .chat
                .preservation(target_format(to)?, &excluded, &modes);
        }
        self.excluded = excluded;
        Ok(self)
    }
}

impl Library {
    pub fn preview_filtered(
        &self,
        key: &str,
        excluded: &[usize],
        hide_sensitive: bool,
    ) -> Result<crate::Preview> {
        if hide_sensitive {
            ensure!(excluded.is_empty(), "Conflicting copy filters");
            self.preview(key)?.hiding_sensitive()
        } else {
            self.preview_excluding(key, excluded)
        }
    }

    pub fn preview_excluding(&self, key: &str, numbers: &[usize]) -> Result<crate::Preview> {
        self.preview(key)?.excluding(numbers)
    }
    /// One-based image and record numbers include both user and tool images.
    pub fn inspect_image(
        &self,
        key: &str,
        version: &str,
        number: usize,
        to: Option<&str>,
        include_preview: bool,
    ) -> Result<ImageReview> {
        let mut remaining = number.checked_sub(1).context("missing_image")?;
        let (chat, current) = Scan::new(self)
            .source(key, true)
            .map_err(|_| anyhow::anyhow!("unavailable"))?;
        ensure!(current == version, "stale_image");
        let format = to.map(target_format).transpose()?;
        for (index, message) in chat.messages.iter().enumerate() {
            let count = message.image_count();
            if remaining >= count {
                remaining -= count;
                continue;
            }
            let (mime, data, error) = match &message.detail {
                Some(Detail::Image { mime, data }) => (mime, data, None),
                Some(Detail::Result { blocks, error, .. }) => blocks
                    .iter()
                    .filter_map(|b| match b {
                        ToolBlock::Image { mime, data } => Some((mime, data, Some(*error))),
                        _ => None,
                    })
                    .nth(remaining)
                    .context("missing_image")?,
                _ => bail!("missing_image"),
            };
            let status = match (format, error) {
                (None, _) => ImageStatus::Original,
                (Some(f), None) if f.images => ImageStatus::Embedded,
                (Some(f), Some(failed))
                    if f.tool_images(chat.tool_modes()[index].is_native(), failed) =>
                {
                    if f.tools == Tools::Parts {
                        ImageStatus::Attached
                    } else {
                        ImageStatus::Embedded
                    }
                }
                _ => ImageStatus::Omitted,
            };
            let (raster, bytes) = decode(mime, data)?;
            let (width, height) = raster.dimensions();
            let preview = include_preview.then(|| preview_png(raster)).transpose()?;
            return Ok(ImageReview {
                record: index + 1,
                tool: error.is_some(),
                mime: mime.clone(),
                width,
                height,
                bytes,
                resume_limited: status == ImageStatus::Embedded
                    && error == Some(true)
                    && format.is_some_and(Format::limits_error_images),
                status,
                preview,
            });
        }
        bail!("missing_image")
    }
}

fn decode(mime: &str, data: &str) -> Result<(DynamicImage, usize)> {
    const MAX_BYTES: usize = 20 * 1024 * 1024;
    ensure!(data.len() <= MAX_BYTES.div_ceil(3) * 4, "large_image");
    let bytes = STANDARD
        .decode(data)
        .map_err(|_| anyhow::anyhow!("invalid_image"))?;
    ensure!(bytes.len() <= MAX_BYTES, "large_image");
    let format = match mime {
        "image/png" => ImageFormat::Png,
        "image/jpeg" => ImageFormat::Jpeg,
        "image/gif" => ImageFormat::Gif,
        "image/webp" => ImageFormat::WebP,
        _ => bail!("invalid_image"),
    };
    ensure!(
        image::guess_format(&bytes).ok() == Some(format),
        "invalid_image"
    );
    let mut reader = ImageReader::with_format(Cursor::new(&bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(image_error)?;
    let (w, h) = decoder.dimensions();
    ensure!(
        u64::from(w) * u64::from(h) <= 16_777_216 && decoder.total_bytes() <= 96 * 1024 * 1024,
        "large_image"
    );
    let orientation = decoder.orientation().map_err(image_error)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(image_error)?;
    image.apply_orientation(orientation);
    Ok((image, bytes.len()))
}

fn image_error(error: image::ImageError) -> anyhow::Error {
    match error {
        image::ImageError::Limits(_) => anyhow::anyhow!("large_image"),
        _ => anyhow::anyhow!("invalid_image"),
    }
}

// Only pixels cross IPC. Strip EXIF, profiles, comments, animation and trailing data.
// The original bytes in the copy pipeline are independent of this display rendition.
fn preview_png(image: DynamicImage) -> Result<String> {
    let image = if image.width().max(image.height()) > 2880 {
        image.thumbnail(2880, 2880)
    } else {
        image
    };
    let mut png = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image.into_rgba8())
        .write_to(&mut png, ImageFormat::Png)
        .map_err(image_error)?;
    Ok(format!(
        "data:image/png;base64,{}",
        STANDARD.encode(png.into_inner())
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(format: ImageFormat, width: u32) -> String {
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::new_rgb8(width, 2)
            .write_to(&mut bytes, format)
            .unwrap();
        STANDARD.encode(bytes.into_inner())
    }

    #[test]
    fn bounded_static_previews_for_all_four_formats() {
        for (mime, format) in [
            ("image/jpeg", ImageFormat::Jpeg),
            ("image/webp", ImageFormat::WebP),
            ("image/gif", ImageFormat::Gif),
            ("image/png", ImageFormat::Png),
        ] {
            let (image, _) = decode(mime, &fixture(format, 8)).unwrap();
            assert_eq!(image.dimensions(), (8, 2));
            assert!(preview_png(image)
                .unwrap()
                .starts_with("data:image/png;base64,iVBOR"));
        }
        let (wide, _) = decode("image/png", &fixture(ImageFormat::Png, 3500)).unwrap();
        let shown = preview_png(wide).unwrap();
        let bytes = STANDARD.decode(shown.split_once(',').unwrap().1).unwrap();
        assert_eq!(image::load_from_memory(&bytes).unwrap().width(), 2880);
    }

    #[test]
    fn reject_mislabeled_oversized_and_invalid_bytes() {
        assert!(decode("image/png", &fixture(ImageFormat::WebP, 2)).is_err());
        assert!(decode("image/png", &STANDARD.encode(b"<svg/>")).is_err());
        assert!(decode("image/svg+xml", &fixture(ImageFormat::Png, 2)).is_err());
        assert!(decode("image/png", "QUJD").is_err());
        assert_eq!(
            decode("image/png", &fixture(ImageFormat::Png, 8193))
                .unwrap_err()
                .to_string(),
            "large_image"
        );
    }
}
