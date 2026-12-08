//! 跨平台终端音乐播放器（rodio + symphonia + cpal）。
//!
//! 用法:
//!     player 歌1.mp3 歌2.m4a      # 播放指定文件（自动开播）
//!     player ~/Music              # 扫描目录加入播放列表
//!     player                      # 扫描当前目录
//!
//! 按键:
//!     ↑/↓ 或 j/k   选择曲目
//!     Enter        播放选中曲目
//!     空格         暂停 / 继续
//!     n / p        下一首 / 上一首
//!     q            退出
//!
//! 平台支持：macOS (CoreAudio) / Linux (ALSA/PulseAudio) / Windows (WASAPI)，
//! 由 cpal 在编译期按目标平台选择后端；解码由 symphonia 完成（rodio 默认）。

mod audio;
mod playlist;
mod ui;

use std::io;
use std::panic;
use std::process::exit;
use std::time::Duration;

use clap::Parser;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::{Terminal, backend::CrosstermBackend};

use audio::Player;
use playlist::{collect_tracks, AUDIO_EXTS};

#[derive(Parser)]
#[command(
    name = "player",
    about = "跨平台终端音乐播放器（rodio + symphonia + cpal）：播放列表、暂停、进度条。",
    long_about = None
)]
struct Args {
    /// 音频文件或目录（默认扫描当前目录）
    #[arg(required = false)]
    paths: Vec<String>,
}

/// 按键处理（与原版 player.py 的按键表一致）。
fn handle_key(player: &mut Player, should_quit: &mut bool, key: KeyEvent) {
    let len = player.playlist.len() as isize;
    match key.code {
        KeyCode::Char('q') | KeyCode::Char('Q') => *should_quit = true,
        KeyCode::Up | KeyCode::Char('k') => {
            player.index = if player.index >= 0 {
                (player.index - 1).max(0)
            } else {
                0
            };
        }
        KeyCode::Down | KeyCode::Char('j') => {
            player.index = (player.index + 1).min(len - 1);
        }
        KeyCode::Enter => player.play(player.index),
        KeyCode::Char(' ') => player.toggle_pause(),
        KeyCode::Char('n') => {
            let nxt = (player.index + 1).min(len - 1);
            player.play(nxt);
        }
        KeyCode::Char('p') => {
            let prev = (player.index - 1).max(0);
            player.play(prev);
        }
        _ => {}
    }
}

fn run(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    player: &mut Player,
    should_quit: &mut bool,
) -> io::Result<()> {
    loop {
        terminal.draw(|frame| ui::render(frame, player))?;
        if *should_quit {
            break;
        }
        // 播放结束自动下一首（轮询 rodio Player::empty）
        if player.finished() {
            let nxt = player.index + 1;
            player.index = -1;
            if (nxt as usize) < player.playlist.len() {
                player.play(nxt);
            } else {
                player.stop();
            }
        }
        // 至多等待 200ms，以便轮询播放状态
        if event::poll(Duration::from_millis(200))? {
            match event::read()? {
                Event::Key(k) if k.kind == KeyEventKind::Press => {
                    handle_key(player, should_quit, k)
                }
                _ => {}
            }
        }
    }
    Ok(())
}

fn main() {
    let args = Args::parse();
    let explicit = !args.paths.is_empty();
    let search_paths: Vec<String> = if args.paths.is_empty() {
        vec![".".to_string()]
    } else {
        args.paths
    };

    let tracks = collect_tracks(&search_paths);
    if tracks.is_empty() {
        println!("错误: 没有找到可播放的音频文件。");
        let mut exts: Vec<&str> = AUDIO_EXTS.to_vec();
        exts.sort();
        println!("支持的格式: {}", exts.join(", "));
        exit(1);
    }

    // 打开音频设备（无设备时快速失败，给出明确错误）
    let mut player = match Player::new(tracks) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("错误: {}", e);
            exit(1);
        }
    };
    // 显式指定文件/目录时直接开播（文档意图；原版 player.py 的 len(argv)>2 疑为笔误）
    if explicit {
        player.play(0);
    }

    // 进入 TUI
    if enable_raw_mode().is_err() || execute!(io::stdout(), EnterAlternateScreen).is_err() {
        player.stop();
        println!("错误: 无法初始化终端。");
        exit(1);
    }
    let default_hook = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
        default_hook(info);
    }));

    let mut terminal = match Terminal::new(CrosstermBackend::new(io::stdout())) {
        Ok(t) => t,
        Err(e) => {
            let _ = disable_raw_mode();
            let _ = execute!(io::stdout(), LeaveAlternateScreen);
            player.stop();
            println!("错误: 无法创建终端: {}", e);
            exit(1);
        }
    };

    let mut should_quit = false;
    let result = run(&mut terminal, &mut player, &mut should_quit);

    let _ = disable_raw_mode();
    let _ = execute!(io::stdout(), LeaveAlternateScreen);
    player.stop();

    if let Err(e) = result {
        eprintln!("错误: {}", e);
        exit(1);
    }
}