use std::{
    fmt,
    path::{Path, PathBuf},
};

use crate::compose::model::{TextContent, ValidationError};

pub const MAX_ALBUM_ITEMS: usize = 10;
pub const FILE_SIZE_LIMIT: u64 = 2000 * 1024 * 1024;
pub const FILE_SIZE_PREMIUM_LIMIT: u64 = 4000 * 1024 * 1024;
pub const MAX_THUMBNAIL_ASPECT_RATIO: u32 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionOrigin {
    FilePicker,
    DragDrop,
    Clipboard,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserSelectedPath {
    path: PathBuf,
    origin: SelectionOrigin,
}

impl UserSelectedPath {
    pub fn from_file_picker(path: impl Into<PathBuf>) -> Self {
        Self::new(path, SelectionOrigin::FilePicker)
    }

    pub fn from_drag_drop(path: impl Into<PathBuf>) -> Self {
        Self::new(path, SelectionOrigin::DragDrop)
    }

    pub fn from_clipboard(path: impl Into<PathBuf>) -> Self {
        Self::new(path, SelectionOrigin::Clipboard)
    }

    fn new(path: impl Into<PathBuf>, origin: SelectionOrigin) -> Self {
        Self {
            path: path.into(),
            origin,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn origin(&self) -> SelectionOrigin {
        self.origin
    }

    pub fn into_path_buf(self) -> PathBuf {
        self.path
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AttachmentKind {
    Photo,
    Video,
    Music,
    #[default]
    File,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AttachmentMetadata {
    pub size: u64,
    pub mime_type: String,
    pub kind: AttachmentKind,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_ms: Option<u64>,
    pub animated: bool,
    pub has_audio: bool,
    pub supports_streaming: bool,
}

impl AttachmentMetadata {
    pub fn validate(&self, premium: bool) -> Result<(), AttachmentError> {
        if self.size == 0 {
            return Err(AttachmentError::EmptyFile);
        }
        let limit = if premium {
            FILE_SIZE_PREMIUM_LIMIT
        } else {
            FILE_SIZE_LIMIT
        };
        if self.size > limit {
            return Err(AttachmentError::TooLargeFile {
                size: self.size,
                limit,
            });
        }
        if self.mime_type.trim().is_empty() || self.mime_type.chars().any(char::is_control) {
            return Err(AttachmentError::InvalidMimeType);
        }
        if matches!(self.kind, AttachmentKind::Photo | AttachmentKind::Video) {
            let width = self.width.ok_or(AttachmentError::MissingDimensions)?;
            let height = self.height.ok_or(AttachmentError::MissingDimensions)?;
            validate_media_dimensions(width, height)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PreparedFile {
    pub source: UserSelectedPath,
    pub display_name: String,
    pub metadata: AttachmentMetadata,
    pub caption: TextContent,
    pub spoiler: bool,
    pub ttl_seconds: Option<i32>,
    pub send_large_photo: bool,
    pub force_file: bool,
    pub album_blocked: bool,
}

impl PreparedFile {
    pub fn new(
        source: UserSelectedPath,
        metadata: AttachmentMetadata,
        premium: bool,
    ) -> Result<Self, AttachmentError> {
        let display_name = safe_file_name_from_path(source.path())?;
        let result = Self {
            source,
            display_name,
            metadata,
            caption: TextContent::default(),
            spoiler: false,
            ttl_seconds: None,
            send_large_photo: false,
            force_file: false,
            album_blocked: false,
        };
        result.validate(premium)?;
        Ok(result)
    }

    pub fn validate(&self, premium: bool) -> Result<(), AttachmentError> {
        validate_file_name(&self.display_name)?;
        self.metadata.validate(premium)?;
        self.caption.validate()?;
        if self.ttl_seconds.is_some_and(|seconds| seconds <= 0) {
            return Err(AttachmentError::InvalidTtl);
        }
        Ok(())
    }

    pub fn set_display_name(&mut self, name: impl Into<String>) -> Result<(), AttachmentError> {
        self.display_name = safe_file_name(&name.into())?;
        Ok(())
    }

    pub fn album_type(&self, send_images_as_photos: bool) -> AlbumType {
        if self.album_blocked {
            return AlbumType::None;
        }
        match (self.metadata.kind, self.force_file) {
            (AttachmentKind::Music, false) => AlbumType::Music,
            (AttachmentKind::Photo | AttachmentKind::Video, false) => {
                if send_images_as_photos {
                    AlbumType::PhotoVideo
                } else {
                    AlbumType::File
                }
            }
            _ => AlbumType::File,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AlbumType {
    #[default]
    None,
    PhotoVideo,
    Music,
    File,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SendFilesWay {
    pub group_files: bool,
    pub send_images_as_photos: bool,
    pub send_large_photos: bool,
}

impl Default for SendFilesWay {
    fn default() -> Self {
        Self {
            group_files: true,
            send_images_as_photos: true,
            send_large_photos: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PreparedGroup {
    pub files: Vec<PreparedFile>,
    pub album_type: AlbumType,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PreparedBundle {
    pub groups: Vec<PreparedGroup>,
    pub way: SendFilesWay,
    pub total_count: usize,
}

pub fn divide_by_groups(
    files: Vec<PreparedFile>,
    way: SendFilesWay,
    slowmode: bool,
) -> Result<PreparedBundle, AttachmentError> {
    if files.is_empty() {
        return Err(AttachmentError::EmptySelection);
    }
    let total_count = files.len();
    let group_files = way.group_files || slowmode;
    let mut groups = Vec::new();
    let mut current = Vec::new();
    let mut current_type = AlbumType::None;

    let flush =
        |groups: &mut Vec<PreparedGroup>, current: &mut Vec<PreparedFile>, kind: AlbumType| {
            if current.is_empty() {
                return;
            }
            let album_type = if current.len() > 1 {
                kind
            } else {
                AlbumType::None
            };
            groups.push(PreparedGroup {
                files: std::mem::take(current),
                album_type,
            });
        };

    for file in files {
        let file_type = if group_files {
            file.album_type(way.send_images_as_photos)
        } else {
            AlbumType::None
        };
        if file_type == AlbumType::None {
            flush(&mut groups, &mut current, current_type);
            current_type = AlbumType::None;
            groups.push(PreparedGroup {
                files: vec![file],
                album_type: AlbumType::None,
            });
            continue;
        }
        if current_type != AlbumType::None
            && (current_type != file_type || current.len() == MAX_ALBUM_ITEMS)
        {
            flush(&mut groups, &mut current, current_type);
        }
        current_type = file_type;
        current.push(file);
    }
    flush(&mut groups, &mut current, current_type);

    Ok(PreparedBundle {
        groups,
        way,
        total_count,
    })
}

pub fn validate_media_dimensions(width: u32, height: u32) -> Result<(), AttachmentError> {
    if width == 0 || height == 0 {
        return Err(AttachmentError::InvalidDimensions);
    }
    if u64::from(width) > u64::from(height) * u64::from(MAX_THUMBNAIL_ASPECT_RATIO)
        || u64::from(height) > u64::from(width) * u64::from(MAX_THUMBNAIL_ASPECT_RATIO)
    {
        return Err(AttachmentError::InvalidAspectRatio);
    }
    Ok(())
}

pub fn safe_file_name_from_path(path: &Path) -> Result<String, AttachmentError> {
    let name = path.file_name().ok_or(FileNameError::Missing)?;
    let name = name.to_str().ok_or(FileNameError::NonUnicode)?;
    safe_file_name(name)
}

pub fn safe_file_name(name: &str) -> Result<String, AttachmentError> {
    validate_file_name(name)?;
    Ok(name.to_owned())
}

pub fn validate_file_name(name: &str) -> Result<(), FileNameError> {
    if name.is_empty() {
        return Err(FileNameError::Empty);
    }
    if name.len() > 255 {
        return Err(FileNameError::TooLong);
    }
    if name == "." || name == ".." {
        return Err(FileNameError::RelativeComponent);
    }
    if name.chars().any(|character| {
        character.is_control()
            || matches!(
                character,
                '/' | '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*'
            )
    }) {
        return Err(FileNameError::UnsafeCharacter);
    }
    if name.ends_with(['.', ' ']) || name.starts_with(' ') {
        return Err(FileNameError::UnsafeBoundary);
    }
    let stem = name.split('.').next().unwrap_or_default();
    let upper = stem.to_ascii_uppercase();
    if matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || upper
            .strip_prefix("COM")
            .is_some_and(|rest| matches!(rest, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9"))
        || upper
            .strip_prefix("LPT")
            .is_some_and(|rest| matches!(rest, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9"))
    {
        return Err(FileNameError::Reserved);
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileNameError {
    Missing,
    NonUnicode,
    Empty,
    TooLong,
    RelativeComponent,
    UnsafeCharacter,
    UnsafeBoundary,
    Reserved,
}

impl fmt::Display for FileNameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::Missing => "The selected path has no file name",
            Self::NonUnicode => "The file name is not valid Unicode",
            Self::Empty => "The file name is empty",
            Self::TooLong => "The file name exceeds 255 UTF-8 bytes",
            Self::RelativeComponent => "Relative path components are not file names",
            Self::UnsafeCharacter => {
                "The file name contains a path separator or reserved character"
            }
            Self::UnsafeBoundary => "The file name has an unsafe leading or trailing character",
            Self::Reserved => "The file name is reserved by the operating system",
        };
        f.write_str(text)
    }
}

impl std::error::Error for FileNameError {}

#[derive(Debug)]
pub enum AttachmentError {
    EmptySelection,
    EmptyFile,
    TooLargeFile { size: u64, limit: u64 },
    InvalidMimeType,
    MissingDimensions,
    InvalidDimensions,
    InvalidAspectRatio,
    InvalidTtl,
    FileName(FileNameError),
    Validation(ValidationError),
}

impl fmt::Display for AttachmentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptySelection => f.write_str("No files were selected"),
            Self::EmptyFile => f.write_str("The selected file is empty"),
            Self::TooLargeFile { size, limit } => {
                write!(f, "The selected file is {size} bytes; the limit is {limit}")
            }
            Self::InvalidMimeType => f.write_str("The attachment has an invalid MIME type"),
            Self::MissingDimensions => f.write_str("Photo/video dimensions are missing"),
            Self::InvalidDimensions => f.write_str("Photo/video dimensions must be positive"),
            Self::InvalidAspectRatio => f.write_str("Photo/video aspect ratio exceeds 20:1"),
            Self::InvalidTtl => f.write_str("Attachment TTL must be positive"),
            Self::FileName(error) => error.fmt(f),
            Self::Validation(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for AttachmentError {}

impl From<FileNameError> for AttachmentError {
    fn from(error: FileNameError) -> Self {
        Self::FileName(error)
    }
}

impl From<ValidationError> for AttachmentError {
    fn from(error: ValidationError) -> Self {
        Self::Validation(error)
    }
}
