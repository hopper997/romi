//! 预览派生：从多份原始表示里挑一份能显示的，算出 kind 与 title。
//! **这是派生结果，不是存储形式** —— 库里存的永远是原始 (format, bytes)。

use crate::formats::{FILE_FORMATS, IMAGE_FORMATS, TEXT_FORMATS};
use std::path::Path;

use super::TITLE_MAX;

/// 一条历史能显示成什么样。**这是派生结果，不是存储形式** ——
/// 库里存的永远是原始 (format, bytes) 多份表示，这里只是挑一份出来画。
#[derive(Debug, PartialEq)]
pub enum Preview {
    Text(String),
    /// PNG 字节，交给 UI 解码成缩略图
    Image(Vec<u8>),
    Files(Vec<String>),
}

impl Preview {
    /// 存进 items.kind 的字符串，列表据此决定行怎么画。
    /// 三个分支分别返回 "Text" / "Image" / "Files"。
    pub fn kind(&self) -> &'static str {
        match self {
            Preview::Text(_) => "Text",
            Preview::Image(_) => "Image",
            Preview::Files(_) => "Files",
        }
    }

    /// 存进 items.title 的短文本，列表直接显示它，不必碰 BLOB。
    /// Text  → 折叠连续空白为单个空格、去掉首尾空白、截断到 TITLE_MAX 个字符（按字符不是字节，中文会炸）
    /// Image → None。尺寸数字对"认出这是哪张图"没有帮助，界面上直接给大预览图。
    /// Files → 第一个路径的文件名；空列表给 None
    pub fn title(&self) -> Option<String> {
        match self {
            Preview::Text(s) => {
                let collapsed = s.split_whitespace().collect::<Vec<_>>().join(" ");
                Some(collapsed.chars().take(TITLE_MAX).collect())
            }
            Preview::Image(_) => None,
            Preview::Files(paths) => paths
                .first()
                .and_then(|p| Path::new(p).file_name())
                .map(|n| n.to_string_lossy().into_owned()),
        }
    }
}

/// 从多份原始表示里挑一份能显示的。
/// 优先级：Files > Image > Text。
/// 理由：复制文件时剪贴板同时带 file-url 和文本表示，显示路径比显示文本有用；
///       截图同时带 png 和 tiff，只认 IMAGE_FORMATS 里的 png。
/// 一份都匹配不上时返回 Preview::Text(String::new())。
pub fn preview(contents: &[(String, Vec<u8>)]) -> Preview {
    let find = |names: &[&str]| contents.iter().find(|(f, _)| names.contains(&f.as_str()));
    if find(FILE_FORMATS).is_some() {
        // 剪贴板可能带多条 file-url，全收；mac 是 file:// URL，win 是裸路径
        let paths = contents
            .iter()
            .filter(|(f, _)| FILE_FORMATS.contains(&f.as_str()))
            .map(|(_, b)| {
                let s = String::from_utf8_lossy(b);
                // file:// URL 要解码：%E4%B8%AD → 中。Url 顺带处理 file://localhost/
                // 和 Windows 的 file:///C:/。不是 URL（Windows 直接给裸路径）就原样用。
                url::Url::parse(&s)
                    .ok()
                    .and_then(|u| u.to_file_path().ok())
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|| s.into_owned())
            })
            .collect();
        return Preview::Files(paths);
    }
    if let Some((_, bytes)) = find(IMAGE_FORMATS) {
        return Preview::Image(bytes.clone());
    }
    if let Some((_, bytes)) = find(TEXT_FORMATS) {
        return Preview::Text(String::from_utf8_lossy(bytes).into_owned());
    }
    Preview::Text(String::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> (String, Vec<u8>) {
        ("public.utf8-plain-text".into(), s.as_bytes().to_vec())
    }

    #[test]
    fn test_preview_priority_and_title() {
        // 纯文本：折叠空白 + 截断
        // preview 保留原文，折叠空白是 title() 的活
        let p = preview(&[text("  hello \n\t world  ")]);
        assert_eq!(p, Preview::Text("  hello \n\t world  ".into()));
        assert_eq!(p.kind(), "Text");
        assert_eq!(p.title().as_deref(), Some("hello world"));

        let long = "中".repeat(500);
        assert_eq!(
            preview(&[text(&long)]).title().unwrap().chars().count(),
            TITLE_MAX
        );

        // 图片优先于文本
        let png = vec![1u8, 2, 3];
        let p = preview(&[text("ignored"), ("public.png".into(), png.clone())]);
        assert_eq!(p, Preview::Image(png));
        assert_eq!(p.kind(), "Image");
        // 图片不给标题：列表里画的是预览图本身，不是尺寸数字
        assert_eq!(p.title(), None);
        // 文件优先于一切
        let p = preview(&[
            text("ignored"),
            ("public.png".into(), vec![1]),
            ("public.file-url".into(), b"file:///tmp/a.txt".to_vec()),
        ]);
        assert_eq!(p.kind(), "Files");
        assert_eq!(p.title().as_deref(), Some("a.txt"));

        // percent-decoding：中文文件名不能显示成 %E4%B8%AD
        let p = preview(&[(
            "public.file-url".into(),
            b"file:///tmp/%E4%B8%AD%E6%96%87%20%E5%90%8D.txt".to_vec(),
        )]);
        assert_eq!(p.title().as_deref(), Some("中文 名.txt"));

        // 裸路径（Windows get_files 给的）原样保留
        let p = preview(&[("CF_HDROP".into(), b"C:\\tmp\\a.txt".to_vec())]);
        assert_eq!(p.kind(), "Files");

        // 认不出的格式
        assert_eq!(
            preview(&[("未知".into(), vec![1])]),
            Preview::Text(String::new())
        );
    }
}
