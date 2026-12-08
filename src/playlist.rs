//! 播放列表收集：从文件/目录收集音频文件，按绝对路径去重。
//! 与原版 player.py 的 collect_tracks 行为一致。

use std::path::{Path, PathBuf};

/// 支持的音频扩展名（与原版 AUDIO_EXTS 一致）。
pub const AUDIO_EXTS: [&str; 8] = [".mp3", ".m4a", ".wav", ".aiff", ".aif", ".aac", ".flac", ".ogg"];

/// 用户主目录：POSIX 用 HOME，Windows 用 USERPROFILE（对齐 Python expanduser 语义）。
fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// 展开前导 `~` 为用户主目录。
pub fn expand_user(p: &str) -> PathBuf {
    if p == "~" {
        if let Some(home) = home_dir() {
            return home;
        }
    }
    if let Some(rest) = p.strip_prefix("~/") {
        if let Some(home) = home_dir() {
            return home.join(rest);
        }
    }
    PathBuf::from(p)
}

/// 扩展名是否在支持列表（大小写不敏感）。
pub fn has_audio_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| {
            let lower = format!(".{}", e.to_lowercase());
            AUDIO_EXTS.contains(&lower.as_str())
        })
        .unwrap_or(false)
}

/// 从文件/目录列表收集音频文件（目录只取第一层，按文件名排序），按绝对路径去重。
pub fn collect_tracks(paths: &[String]) -> Vec<PathBuf> {
    let mut tracks: Vec<PathBuf> = Vec::new();
    let mut seen: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();

    for p in paths {
        let path = expand_user(p);
        let files: Vec<PathBuf> = if path.is_dir() {
            let mut v: Vec<PathBuf> = std::fs::read_dir(&path)
                .into_iter()
                .flatten()
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|f| f.is_file() && has_audio_ext(f))
                .collect();
            v.sort();
            v
        } else if path.is_file() {
            vec![path.clone()]
        } else {
            println!("警告: 跳过不存在的路径 {}", p);
            continue;
        };

        for f in files {
            let key = std::path::absolute(&f).unwrap_or_else(|_| f.clone());
            if seen.insert(key) {
                tracks.push(f);
            }
        }
    }
    tracks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_audio_ext_check() {
        assert!(has_audio_ext(Path::new("a.mp3")));
        assert!(has_audio_ext(Path::new("a.MP3")));
        assert!(has_audio_ext(Path::new("a.m4a")));
        assert!(has_audio_ext(Path::new("a.aiff")));
        assert!(!has_audio_ext(Path::new("a.txt")));
        assert!(!has_audio_ext(Path::new("a")));
        assert!(!has_audio_ext(Path::new("a.mp3x")));
    }

    #[test]
    fn expand_user_tilde() {
        // 不依赖具体 HOME 值，只验证 ~ 被展开为绝对路径
        let expanded = expand_user("~");
        assert!(expanded.is_absolute());
        let expanded2 = expand_user("~/Music");
        assert!(expanded2.is_absolute());
        assert!(!expanded2.as_os_str().to_string_lossy().contains('~'));
    }
}