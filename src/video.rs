// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::ffi::OsString;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use zirbe_store::Outgoing;

use crate::voice::Prepared;
use crate::{files, media, transcribe};

pub const NAME: &str = "Video Message.mp4";
pub const PREVIEW: [usize; 2] = [320, 240];
/// Three minutes at the most the encoder may spend come to about 18 MB, which
/// base64 brings to the 25 MB most mail servers accept.
const LONGEST: &str = "180";
const PICTURE_RATE: &str = "750k";
const SOUND_RATE: &str = "48k";

#[derive(Clone)]
pub struct Frame {
    pub number: u64,
    pub rgba: Vec<u8>,
}

pub struct Clip {
    pub mp4: Arc<Vec<u8>>,
    pub length: Duration,
    pub last: Frame,
}

#[derive(Default)]
struct Seen {
    since: Option<Instant>,
    frame: Option<Frame>,
}

pub struct Recording {
    keys: Mutex<Option<ChildStdin>>,
    seen: Arc<Mutex<Seen>>,
    done: Receiver<Result<Clip, String>>,
}

impl Recording {
    pub fn start() -> Result<Recording, String> {
        let camera = camera(Path::new("/sys/class/video4linux")).ok_or("no camera was found")?;
        Recording::of(sources(&camera), camera)
    }

    fn of(sources: Vec<OsString>, camera: PathBuf) -> Result<Recording, String> {
        let work = files::private("work")?;
        let movie = work.join("recording.mp4");
        let log = work.join("ffmpeg.log");
        let errors = std::fs::File::create(&log).map_err(|error| error.to_string())?;
        let spawned = media::tool("ffmpeg")
            .args(["-loglevel", "error", "-y"])
            .args(sources)
            .args(outputs(&movie))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(errors)
            .spawn();
        let mut child = match spawned {
            Ok(child) => child,
            Err(error) => {
                let _ = std::fs::remove_dir_all(&work);
                return Err(if error.kind() == ErrorKind::NotFound {
                    "video messages need ffmpeg, which is not installed".into()
                } else {
                    format!("ffmpeg did not start: {error}")
                });
            }
        };
        let keys = Mutex::new(child.stdin.take());
        let mut pictures = child.stdout.take().expect("a piped output");
        let seen = Arc::new(Mutex::new(Seen::default()));
        let (sender, done) = mpsc::channel();
        let shown = seen.clone();
        std::thread::spawn(move || {
            let mut rgba = vec![0; PREVIEW[0] * PREVIEW[1] * 4];
            let mut number = 0;
            while pictures.read_exact(&mut rgba).is_ok() {
                number += 1;
                let mut seen = shown.lock().expect("preview lock");
                seen.since.get_or_insert_with(Instant::now);
                seen.frame = Some(Frame {
                    number,
                    rgba: rgba.clone(),
                });
            }
            let length = shown
                .lock()
                .expect("preview lock")
                .since
                .map(|at| at.elapsed());
            let ended = child.wait().is_ok_and(|status| status.success());
            let last = shown.lock().expect("preview lock").frame.take();
            let result = match (ended, length, last, std::fs::read(&movie)) {
                (true, Some(length), Some(last), Ok(mp4)) if !mp4.is_empty() => Ok(Clip {
                    mp4: Arc::new(mp4),
                    length,
                    last,
                }),
                _ => Err(reason(
                    &std::fs::read_to_string(&log).unwrap_or_default(),
                    &camera,
                )),
            };
            let _ = std::fs::remove_dir_all(&work);
            let _ = sender.send(result);
        });
        Ok(Recording { keys, seen, done })
    }

    /// How long the camera has been giving pictures, or none before the first.
    pub fn elapsed(&self) -> Option<Duration> {
        let since = self.seen.lock().expect("preview lock").since;
        since.map(|at| at.elapsed())
    }

    pub fn frame(&self, after: u64) -> Option<Frame> {
        let seen = self.seen.lock().expect("preview lock");
        seen.frame
            .as_ref()
            .filter(|frame| frame.number > after)
            .cloned()
    }

    pub fn stop(&self) {
        if let Some(mut keys) = self.keys.lock().expect("ffmpeg's input").take() {
            let _ = keys.write_all(b"q");
        }
    }

    pub fn finished(&self) -> Option<Result<Clip, String>> {
        self.done.try_recv().ok()
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The first camera, by its number. A camera has further devices that give no
/// picture, which the kernel numbers above zero.
fn camera(listed: &Path) -> Option<PathBuf> {
    std::fs::read_dir(listed)
        .ok()?
        .flatten()
        .filter(|device| {
            std::fs::read_to_string(device.path().join("index"))
                .is_ok_and(|index| index.trim() == "0")
        })
        .filter_map(|device| {
            let name = device.file_name().into_string().ok()?;
            Some((name.strip_prefix("video")?.parse::<u32>().ok()?, name))
        })
        .min()
        .map(|(_, name)| Path::new("/dev").join(name))
}

/// The camera and the microphone. The microphone opens after the camera, so
/// its sound is moved by the difference (`-isync`), which needs both to stamp
/// by the wall clock. One decoding thread, and an encoder that holds nothing
/// back, keep the picture from falling behind the sound, which ffmpeg answers
/// by dropping sound.
fn sources(camera: &Path) -> Vec<OsString> {
    let mut sources: Vec<OsString> = [
        "-thread_queue_size",
        "512",
        "-threads",
        "1",
        "-f",
        "v4l2",
        "-ts",
        "abs",
        "-video_size",
        "640x480",
        "-framerate",
        "30",
        "-i",
    ]
    .map(OsString::from)
    .into();
    sources.push(camera.into());
    sources.extend(
        [
            "-thread_queue_size",
            "4096",
            "-isync",
            "0",
            "-f",
            "alsa",
            "-i",
            "default",
        ]
        .map(OsString::from),
    );
    sources
}

fn outputs(movie: &Path) -> Vec<OsString> {
    let [width, height] = PREVIEW;
    let mut outputs: Vec<OsString> = [
        "-map",
        "0:v",
        "-map",
        "1:a",
        "-t",
        LONGEST,
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-tune",
        "zerolatency",
        "-crf",
        "28",
        "-maxrate",
        PICTURE_RATE,
        "-bufsize",
        "1500k",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-ac",
        "1",
        "-b:a",
        SOUND_RATE,
        "-movflags",
        "+faststart",
    ]
    .map(OsString::from)
    .into();
    outputs.push(movie.into());
    outputs.extend(["-map", "0:v", "-t", LONGEST, "-vf"].map(OsString::from));
    outputs.push(
        format!(
            "fps=10,scale={width}:{height}:force_original_aspect_ratio=decrease,\
             pad={width}:{height}:-1:-1"
        )
        .into(),
    );
    outputs.extend(["-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"].map(OsString::from));
    outputs
}

fn reason(log: &str, camera: &Path) -> String {
    let about_camera = log.contains(&*camera.to_string_lossy());
    let device = if about_camera { "camera" } else { "microphone" };
    if log.contains("Device or resource busy") {
        format!("another application is using the {device}")
    } else if log.contains("Permission denied") {
        format!("this account is not allowed to use the {device}")
    } else if about_camera {
        "the camera did not open".into()
    } else if log.contains("audio device") {
        "the microphone did not open".into()
    } else {
        match log.lines().rfind(|line| !line.trim().is_empty()) {
            Some(line) => line.trim().to_string(),
            None => "nothing was recorded".into(),
        }
    }
}

pub fn prepare(mp4: Arc<Vec<u8>>, words: Vec<String>) -> Receiver<Result<Prepared, String>> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let transcript = transcribe::received(NAME.into(), mp4.to_vec(), words)
            .recv()
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default();
        let _ = sender.send(Ok(Prepared {
            file: Outgoing {
                name: NAME.into(),
                bytes: Arc::unwrap_or_clone(mp4),
            },
            transcript,
        }));
    });
    receiver
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(length: &str) -> Vec<OsString> {
        let picture = format!("testsrc=size=640x480:rate=30:duration={length}");
        let sound = format!("sine=frequency=440:duration={length}");
        [
            "-re", "-f", "lavfi", "-i", &picture, "-re", "-f", "lavfi", "-i", &sound,
        ]
        .map(OsString::from)
        .into()
    }

    fn ended(recording: &Recording) -> Result<Clip, String> {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if let Some(result) = recording.finished() {
                return result;
            }
            assert!(Instant::now() < deadline, "the recording did not end");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn has_ffmpeg() -> bool {
        media::tool("ffmpeg").arg("-version").output().is_ok()
    }

    #[test]
    fn stopping_a_recording_keeps_what_was_filmed() {
        if !has_ffmpeg() {
            return;
        }
        let recording = Recording::of(drawn("60"), "/dev/video0".into()).expect("a recording");
        let deadline = Instant::now() + Duration::from_secs(20);
        while recording.frame(5).is_none() {
            assert!(Instant::now() < deadline, "no preview");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(recording.elapsed().is_some());
        recording.stop();
        let clip = ended(&recording).expect("a clip");
        assert_eq!(&clip.mp4[4..8], b"ftyp");
        assert_eq!(clip.last.rgba.len(), PREVIEW[0] * PREVIEW[1] * 4);
        assert!(clip.length < Duration::from_secs(30));
    }

    #[test]
    fn a_source_that_does_not_open_ends_the_recording_with_a_reason() {
        if !has_ffmpeg() {
            return;
        }
        let missing = "/dev/video-missing";
        let mut sources: Vec<OsString> = ["-f", "v4l2", "-i", missing].map(OsString::from).into();
        sources.extend(drawn("1").split_off(5));
        let recording = Recording::of(sources, missing.into()).expect("a recording");
        assert_eq!(
            ended(&recording).err().as_deref(),
            Some("the camera did not open")
        );
    }

    #[test]
    fn a_busy_device_is_named() {
        let camera = Path::new("/dev/video0");
        assert_eq!(
            reason(
                "[in#0] Error opening input: Device or resource busy\nError opening input file /dev/video0.\n",
                camera
            ),
            "another application is using the camera"
        );
        assert_eq!(
            reason(
                "[alsa] cannot open audio device default (Device or resource busy)\nError opening input file default.\n",
                camera
            ),
            "another application is using the microphone"
        );
        assert_eq!(reason("", camera), "nothing was recorded");
    }

    #[test]
    fn the_camera_is_the_first_device_that_gives_pictures() {
        let listed = std::env::temp_dir().join(format!("zirbe-cameras-{}", std::process::id()));
        for (name, index) in [("video10", "0"), ("video2", "0"), ("video1", "1")] {
            std::fs::create_dir_all(listed.join(name)).expect("a folder");
            std::fs::write(listed.join(name).join("index"), format!("{index}\n")).expect("a file");
        }
        assert_eq!(camera(&listed), Some("/dev/video2".into()));
        assert_eq!(camera(&listed.join("none")), None);
        let _ = std::fs::remove_dir_all(listed);
    }

    #[test]
    fn the_longest_recording_fits_in_a_message() {
        let bits = |rate: &str| rate.trim_end_matches('k').parse::<usize>().expect("a rate") * 1000;
        let seconds: usize = LONGEST.parse().expect("seconds");
        let bytes = (bits(PICTURE_RATE) + bits(SOUND_RATE)) * seconds / 8;
        assert!(bytes * 4 / 3 < files::LARGE);
    }
}
