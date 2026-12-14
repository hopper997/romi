//! 列表交互里的纯计算，弹窗和托盘面板共用。

/// 列表重排后选中该落在哪：**同一视觉位置**，鼠标没动，那里现在是下一条。
/// 删除/清空后选中不许跳回顶部。
pub fn keep_place(ix: usize, len: usize) -> usize {
    ix.min(len.saturating_sub(1))
}

#[cfg(test)]
mod tests {
    /// 删除/置顶后选中不许跳回顶部；列表空了要落在 0。
    #[test]
    fn test_keep_place_after_reorder() {
        assert_eq!(super::keep_place(5, 9), 5);
        assert_eq!(super::keep_place(5, 6), 5);
        assert_eq!(super::keep_place(5, 5), 4);
        assert_eq!(super::keep_place(5, 0), 0);
    }
}
