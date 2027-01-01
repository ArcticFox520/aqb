//! Answer image file storage and processing adapters.

use std::io::Cursor;

use aqb_application::learning::{
    AiImageData, AnswerFileStore, AnswerImageProcessor, CompressOptions, CropRect, ImageInfo,
    MediaError, ProcessImageSpec, ProcessedImage, StoredAnswerFile,
};
use async_trait::async_trait;
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat};

use crate::files::{FileStorage, FileStorageError, StorageArea};

const MAX_PIXELS: u64 = 40_000_000;
const MAX_AI_IMAGE_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone)]
pub struct FileAnswerFileStore {
    storage: FileStorage,
}

impl FileAnswerFileStore {
    pub fn new(storage: FileStorage) -> Self {
        Self { storage }
    }
}

fn file_error(error: FileStorageError) -> MediaError {
    match error {
        FileStorageError::NotFound(_) => MediaError::invalid("附件文件不存在"),
        FileStorageError::InvalidPath(_) | FileStorageError::OutsideArea(_) => {
            MediaError::invalid("附件文件路径非法")
        }
        FileStorageError::Io(_) => MediaError::unavailable("附件文件读写失败"),
    }
}

#[async_trait]
impl AnswerFileStore for FileAnswerFileStore {
    async fn save_original(
        &self,
        filename: &str,
        bytes: &[u8],
    ) -> Result<StoredAnswerFile, MediaError> {
        let stored = self
            .storage
            .save(StorageArea::Answers, Some(filename), bytes)
            .map_err(file_error)?;
        Ok(StoredAnswerFile {
            relative_path: stored.relative_path,
            size_bytes: stored.size_bytes,
            sha256: stored.sha256,
        })
    }

    async fn save_processed(&self, bytes: &[u8]) -> Result<StoredAnswerFile, MediaError> {
        let stored = self
            .storage
            .save(StorageArea::Answers, Some("processed"), bytes)
            .map_err(file_error)?;
        Ok(StoredAnswerFile {
            relative_path: stored.relative_path,
            size_bytes: stored.size_bytes,
            sha256: stored.sha256,
        })
    }

    async fn read(&self, relative_path: &str) -> Result<Vec<u8>, MediaError> {
        self.storage
            .read(StorageArea::Answers, relative_path)
            .map_err(file_error)
    }

    async fn resolve_path(&self, relative_path: &str) -> Result<std::path::PathBuf, MediaError> {
        self.storage
            .resolve_path(StorageArea::Answers, relative_path)
            .map_err(file_error)
    }

    async fn delete(&self, relative_path: &str) -> Result<bool, MediaError> {
        self.storage
            .delete(StorageArea::Answers, relative_path)
            .map_err(file_error)
    }
}

#[derive(Clone, Default)]
pub struct DefaultAnswerImageProcessor;

impl DefaultAnswerImageProcessor {
    pub fn new() -> Self {
        Self
    }
}

fn detect_format(bytes: &[u8]) -> Result<ImageFormat, MediaError> {
    let format =
        image::guess_format(bytes).map_err(|_| MediaError::unsupported("不支持的图片格式"))?;
    match format {
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP => Ok(format),
        _ => Err(MediaError::unsupported("仅支持 PNG、JPEG、WebP 图片")),
    }
}

fn mime_for(format: ImageFormat) -> &'static str {
    match format {
        ImageFormat::Png => "image/png",
        ImageFormat::Jpeg => "image/jpeg",
        ImageFormat::WebP => "image/webp",
        _ => "application/octet-stream",
    }
}

fn inspect_bytes(bytes: &[u8]) -> Result<(ImageFormat, u32, u32, DynamicImage), MediaError> {
    let format = detect_format(bytes)?;
    let reader = image::ImageReader::with_format(Cursor::new(bytes), format);
    let (width, height) = reader
        .into_dimensions()
        .map_err(|_| MediaError::invalid("图片尺寸无法读取"))?;
    if width == 0 || height == 0 {
        return Err(MediaError::invalid("图片尺寸非法"));
    }
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(MediaError::too_large("图片像素过大"));
    }
    let image = image::load_from_memory_with_format(bytes, format)
        .map_err(|_| MediaError::invalid("图片无法解码"))?;
    Ok((format, width, height, image))
}

fn validate_spec(spec: &ProcessImageSpec) -> Result<(), MediaError> {
    if !matches!(spec.rotation_degrees, 0 | 90 | 180 | 270) {
        return Err(MediaError::invalid("旋转角度必须为 0/90/180/270"));
    }
    if let Some(crop) = &spec.crop {
        if crop.width == 0 || crop.height == 0 {
            return Err(MediaError::invalid("裁剪宽高必须大于 0"));
        }
    }
    if let Some(compress) = &spec.compress {
        if let Some(max_side) = compress.max_side {
            if !(64..=8192).contains(&max_side) {
                return Err(MediaError::invalid("压缩边长必须在 64 到 8192 之间"));
            }
        }
        if let Some(quality) = compress.quality {
            if !(1..=100).contains(&quality) {
                return Err(MediaError::invalid("压缩质量必须在 1 到 100 之间"));
            }
        }
    }
    Ok(())
}

fn apply_rotation(image: DynamicImage, degrees: i64) -> DynamicImage {
    match degrees {
        90 => image.rotate90(),
        180 => image.rotate180(),
        270 => image.rotate270(),
        _ => image,
    }
}

fn apply_crop(image: DynamicImage, crop: &Option<CropRect>) -> Result<DynamicImage, MediaError> {
    let Some(crop) = crop else {
        return Ok(image);
    };
    let width = image.width();
    let height = image.height();
    if crop.x >= width
        || crop.y >= height
        || crop.x.saturating_add(crop.width) > width
        || crop.y.saturating_add(crop.height) > height
    {
        return Err(MediaError::invalid("裁剪区域超出图片范围"));
    }
    Ok(image.crop_imm(crop.x, crop.y, crop.width, crop.height))
}

fn apply_compress(image: DynamicImage, compress: &Option<CompressOptions>) -> DynamicImage {
    let Some(compress) = compress else {
        return image;
    };
    let Some(max_side) = compress.max_side else {
        return image;
    };
    if image.width() <= max_side && image.height() <= max_side {
        return image;
    }
    image.resize(max_side, max_side, FilterType::Lanczos3)
}

fn encode_image(
    image: &DynamicImage,
    format: ImageFormat,
    quality: Option<u8>,
) -> Result<Vec<u8>, MediaError> {
    let mut cursor = Cursor::new(Vec::new());
    match format {
        ImageFormat::Jpeg => {
            let mut encoder =
                JpegEncoder::new_with_quality(&mut cursor, quality.unwrap_or(85).max(1));
            encoder
                .encode_image(image)
                .map_err(|_| MediaError::invalid("图片编码失败"))?;
        }
        _ => image
            .write_to(&mut cursor, format)
            .map_err(|_| MediaError::invalid("图片编码失败"))?,
    }
    Ok(cursor.into_inner())
}

#[async_trait]
impl AnswerImageProcessor for DefaultAnswerImageProcessor {
    async fn validate(&self, bytes: Vec<u8>) -> Result<ImageInfo, MediaError> {
        let (format, width, height, _) = inspect_bytes(&bytes)?;
        Ok(ImageInfo {
            mime_type: mime_for(format).to_owned(),
            width,
            height,
        })
    }

    async fn process(
        &self,
        bytes: Vec<u8>,
        spec: &ProcessImageSpec,
    ) -> Result<ProcessedImage, MediaError> {
        validate_spec(spec)?;
        let (format, _, _, image) = inspect_bytes(&bytes)?;
        let image = apply_rotation(image, spec.rotation_degrees);
        let image = apply_crop(image, &spec.crop)?;
        let image = apply_compress(image, &spec.compress);
        let width = image.width();
        let height = image.height();
        let quality = spec.compress.as_ref().and_then(|compress| compress.quality);
        let encoded = encode_image(&image, format, quality)?;
        Ok(ProcessedImage {
            bytes: encoded,
            mime_type: mime_for(format).to_owned(),
            width,
            height,
        })
    }

    async fn prepare_ai_image(&self, bytes: Vec<u8>) -> Result<AiImageData, MediaError> {
        let (_, _, _, image) = inspect_bytes(&bytes)?;
        let mut max_side = 2048_u32;
        loop {
            let resized = if image.width() > max_side || image.height() > max_side {
                image.resize(max_side, max_side, FilterType::Lanczos3)
            } else {
                image.clone()
            };
            let mut cursor = Cursor::new(Vec::new());
            let mut encoder = JpegEncoder::new_with_quality(&mut cursor, 82);
            encoder
                .encode_image(&resized)
                .map_err(|_| MediaError::invalid("图片编码失败"))?;
            let encoded = cursor.into_inner();
            if encoded.len() <= MAX_AI_IMAGE_BYTES {
                return Ok(AiImageData {
                    media_type: "image/jpeg".to_owned(),
                    data_base64: BASE64.encode(encoded),
                });
            }
            if max_side <= 512 {
                return Err(MediaError::too_large("图片过大，无法压缩到 AI 限制内"));
            }
            max_side = (max_side * 3 / 4).max(512);
        }
    }
}
