//! 平台原生格式名与分类名单。**这是唯一的「平台概念」落点之一** ——
//! 存进库的就是这些名字，写回时原样塞回，所以 mac 的 UTI 和 Windows 的格式名两套都认。
//! 放在独立模块里，clipboard.rs 和 store.rs 都依赖它，避免 clipboard 反向依赖 store。

// 平台原生格式名。mac 是 UTI，Windows 是格式名。
// 保真要求原样写回，所以存的是平台自己的名字，这里两套都认。
pub const TEXT_FORMATS: &[&str] = &["public.utf8-plain-text", "CF_UNICODETEXT", "text/plain"];
/// 认得出的图片格式。含 mac 独有的 icns / pict / heic 等。
/// 只用于"这条是不是图片"的判定；缩略图固定读 PNG_FORMATS。
pub const IMAGE_FORMATS: &[&str] = &[
    // 通用
    "public.png",
    "public.jpeg",
    "public.tiff",
    "public.gif",
    "public.bmp",
    "public.webp",
    "public.avif",
    "public.svg-image",
    // Apple 独有 / 现代格式
    "public.heic",
    "public.heif",
    "com.apple.icns",
    "com.apple.pict",
    "com.apple.quicktime-image",
    // 反向 DNS 别名
    "com.compuserve.gif",
    "com.microsoft.bmp",
    "com.microsoft.ico",
    // Windows 具名格式
    "PNG",
    "JPEG",
];

/// 缩略图只认这两种：capture 保证一定存了一份 PNG
pub const PNG_FORMATS: &[&str] = &["public.png", "PNG"];
pub const FILE_FORMATS: &[&str] = &["public.file-url", "CF_HDROP"];
