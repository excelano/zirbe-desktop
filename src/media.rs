// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::path::Path;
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

const SCALE: &str = "scale=480:-2";
/// Passes only frames that are not black: a camera gives black ones while it
/// warms up.
const LIT: &str = "blackframe=amount=0,\
    metadata=select:key=lavfi.blackframe.pblack:value=98:function=less";

/// The first frame of the first ten seconds that `filter` passes.
fn frame(source: &Path, filter: &str) -> Result<Option<Vec<u8>>, String> {
    let output = tool("ffmpeg")
        .args(["-loglevel", "error", "-t", "10", "-i"])
        .arg(source)
        .args(["-frames:v", "1", "-vf", filter])
        .args(["-f", "image2", "-c:v", "png", "pipe:1"])
        .output()
        .map_err(|error| format!("ffmpeg did not start: {error}"))?;
    Ok((output.status.success() && !output.stdout.is_empty()).then_some(output.stdout))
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
            .and_then(|()| match frame(&source, &format!("{LIT},{SCALE}"))? {
                Some(png) => Ok(png),
                None => frame(&source, SCALE)?.ok_or_else(|| "no frame".into()),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn shade_of_poster(name: &str, picture: &str) -> Option<u8> {
        if tool("ffmpeg").arg("-version").output().is_err() {
            return None;
        }
        let work = crate::files::private("work").expect("a folder");
        let movie = work.join(name);
        let made = tool("ffmpeg")
            .args(["-loglevel", "error", "-f", "lavfi", "-i", picture])
            .args(["-pix_fmt", "yuv420p"])
            .arg(&movie)
            .status();
        assert!(made.is_ok_and(|status| status.success()));
        let bytes = std::fs::read(&movie).expect("a video");
        let _ = std::fs::remove_dir_all(&work);
        let png = poster(name, bytes)
            .recv()
            .expect("an answer")
            .expect("a frame");
        let picture = image::load_from_memory(&png).expect("a picture").to_luma8();
        Some(picture.get_pixel(240, 180).0[0])
    }

    #[test]
    fn a_video_that_starts_black_shows_a_later_frame() {
        let picture = "color=white:size=64x48:rate=15:duration=2,\
            drawbox=t=fill:c=black:enable='lt(t,1)'";
        assert!(shade_of_poster("starts-black.mp4", picture).is_none_or(|shade| shade > 200));
    }

    #[test]
    fn a_video_that_is_all_black_still_shows_a_frame() {
        let picture = "color=black:size=64x48:rate=15:duration=2";
        assert!(shade_of_poster("all-black.mp4", picture).is_none_or(|shade| shade < 50));
    }
}
