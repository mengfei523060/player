//! TUI 渲染与格式化工具（ratatui）。
//! 布局与原版 player.py 保持一致：标题行 / 进度条行 / 播放列表 / 帮助行。

use ratatui::{
    layout::{Constraint, Direction, Layout},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{List, ListItem, ListState, Paragraph},
    Frame,
};

use crate::audio::Player;

const HELP_TEXT: &str = "↑/↓ 选择  Enter 播放  空格 暂停/继续  n/p 切歌  q 退出";

/// 秒 → "MM:SS"（与原版 format_time 一致，分钟补零、可超过 60）。
pub fn fmt_mmss(sec: f64) -> String {
    let sec = sec.max(0.0) as i64;
    format!("{:02}:{:02}", sec / 60, sec % 60)
}

/// 进度条（与原版 render_bar 一致：total<=0 时退化为仅显示已播时间）。
pub fn render_bar(elapsed: f64, total: f64, width: usize) -> String {
    if total <= 0.0 {
        return fmt_mmss(elapsed);
    }
    let frac = (elapsed / total).clamp(0.0, 1.0);
    let filled = (frac * width as f64) as usize;
    let mut bar = String::from("[");
    for _ in 0..filled {
        bar.push('█');
    }
    for _ in 0..(width - filled) {
        bar.push('░');
    }
    bar.push(']');
    bar.push(' ');
    bar.push_str(&format!("{}/{}", fmt_mmss(elapsed), fmt_mmss(total)));
    bar
}

/// 按字符数截断并加省略号（复现 Python player.truncate：len<=width-1 不截断）。
pub fn py_truncate(text: &str, width: usize) -> String {
    let limit = width.saturating_sub(1);
    if text.chars().count() <= limit {
        text.to_string()
    } else {
        let keep = width.saturating_sub(2);
        let mut s: String = text.chars().take(keep).collect();
        s.push('…');
        s
    }
}

fn file_name(p: &std::path::Path) -> String {
    p.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.to_string_lossy().into_owned())
}

/// 渲染整个界面。
pub fn render(frame: &mut Frame, player: &Player) {
    let area = frame.area();
    if area.width == 0 || area.height == 0 {
        return;
    }
    let width = area.width as usize;

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // 标题
            Constraint::Length(1), // 进度条
            Constraint::Min(1),    // 播放列表
            Constraint::Length(1), // 帮助
        ])
        .split(area);

    // ---- 标题行 ----
    let title = match player.current_path() {
        None => "未在播放".to_string(),
        Some(p) => {
            if player.paused() {
                format!("♪ {}（已暂停）", file_name(p))
            } else {
                format!("♪ {}", file_name(p))
            }
        }
    };
    frame.render_widget(Paragraph::new(py_truncate(&title, width)), chunks[0]);

    // ---- 进度条行 ----
    if player.current_path().is_some() {
        let bar = render_bar(player.elapsed(), player.current_duration(), 24);
        frame.render_widget(Paragraph::new(py_truncate(&bar, width)), chunks[1]);
    }

    // ---- 播放列表 ----
    let items: Vec<ListItem> = player
        .playlist
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let marker = if i == player.index as usize { "▶" } else { " " };
            let style = if i == player.index as usize {
                Style::default().add_modifier(Modifier::REVERSED)
            } else {
                Style::default()
            };
            ListItem::new(Line::from(Span::styled(
                format!("{} {:>3}. {}", marker, i + 1, file_name(p)),
                style,
            )))
        })
        .collect();

    let mut state = ListState::default();
    if player.index >= 0 {
        state.select(Some(player.index as usize));
    }
    let list = List::new(items)
        .highlight_style(Style::default().add_modifier(Modifier::REVERSED))
        .scroll_padding(2);
    frame.render_stateful_widget(list, chunks[2], &mut state);

    // ---- 帮助行 ----
    frame.render_widget(Paragraph::new(py_truncate(HELP_TEXT, width)), chunks[3]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fmt_mmss_check() {
        assert_eq!(fmt_mmss(0.0), "00:00");
        assert_eq!(fmt_mmss(5.0), "00:05");
        assert_eq!(fmt_mmss(65.0), "01:05");
        assert_eq!(fmt_mmss(3661.0), "61:01"); // 分钟可超过 60
        assert_eq!(fmt_mmss(-5.0), "00:00");
        assert_eq!(fmt_mmss(5.9), "00:05"); // 截断取整
    }

    #[test]
    fn render_bar_check() {
        // total<=0 退化为仅时间
        assert_eq!(render_bar(12.0, 0.0, 24), "00:12");
        // 半程
        let bar = render_bar(12.0, 24.0, 24);
        assert!(bar.starts_with('['));
        assert!(bar.contains("00:12/00:24"));
        assert_eq!(bar.matches('█').count(), 12);
        assert_eq!(bar.matches('░').count(), 12);
        // 全程 / 超长钳制
        let full = render_bar(30.0, 24.0, 24);
        assert_eq!(full.matches('█').count(), 24);
        assert_eq!(full.matches('░').count(), 0);
    }

    #[test]
    fn py_truncate_check() {
        assert_eq!(py_truncate("hello", 10), "hello");
        assert_eq!(py_truncate("hello world", 6), "hell…");
        assert_eq!(py_truncate("abc", 4), "abc"); // len==width-1 不截断
        assert_eq!(py_truncate("abc", 3), "a…"); // len>width-1 截断加省略号
    }
}