// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::process::Command;
use std::sync::mpsc;

use zirbe_store::{Conversation, Reply};

pub use zirbe_store::{is_audio, is_video};

/// A helper program run without a console window, which Windows would
/// otherwise open behind the application for each run.
pub fn tool(program: &str) -> Command {
    #[cfg_attr(
        not(target_os = "windows"),
        expect(unused_mut, reason = "flagged only on Windows")
    )]
    let mut command = Command::new(program);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

pub fn poster(name: &str, bytes: Vec<u8>) -> Reply<Vec<u8>> {
    let (sender, receiver) = mpsc::channel();
    let extension = name
        .rsplit_once('.')
        .map_or("mp4", |(_, extension)| extension)
        .to_string();
    std::thread::spawn(move || {
        let work = match crate::files::private("work") {
            Ok(work) => work,
            Err(error) => {
                let _ = sender.send(Err(error));
                return;
            }
        };
        let source = work.join(format!("video.{extension}"));
        let frame = std::fs::write(&source, &bytes)
            .map_err(|error| error.to_string())
            .and_then(|()| {
                tool("ffmpeg")
                    .args(["-loglevel", "error", "-i"])
                    .arg(&source)
                    .args([
                        "-frames:v",
                        "1",
                        "-vf",
                        "scale=480:-2",
                        "-f",
                        "image2",
                        "-c:v",
                        "png",
                        "pipe:1",
                    ])
                    .output()
                    .map_err(|error| format!("ffmpeg did not start: {error}"))
            })
            .and_then(|output| {
                if output.status.success() && !output.stdout.is_empty() {
                    Ok(output.stdout)
                } else {
                    Err("no frame".into())
                }
            });
        let _ = std::fs::remove_dir_all(&work);
        let _ = sender.send(frame);
    });
    receiver
}

pub fn carries(conversation: &Conversation, test: fn(&str) -> bool) -> bool {
    conversation
        .own_messages()
        .iter()
        .flat_map(|message| &message.attachments)
        .any(|name| test(name))
}

pub fn glyph(conversation: &Conversation) -> &'static str {
    if carries(conversation, is_video) {
        "🎥 "
    } else if carries(conversation, is_audio) {
        "🎤 "
    } else {
        ""
    }
}
