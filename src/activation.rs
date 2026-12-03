// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::cell::RefCell;
use std::io;
use std::mem::ManuallyDrop;
use std::ops::ControlFlow;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use wayland_client::backend::{Backend, ObjectId, WaylandError};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_keyboard, wl_pointer, wl_registry, wl_seat, wl_surface};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum};
use wayland_protocols::xdg::activation::v1::client::{xdg_activation_token_v1, xdg_activation_v1};

const TOKEN_WAIT: Duration = Duration::from_millis(500);
const LAUNCH_WAIT: Duration = Duration::from_millis(250);
const PAUSE: Duration = Duration::from_millis(1);

struct Activation {
    queue: EventQueue<State>,
    state: State,
    activation: xdg_activation_v1::XdgActivationV1,
    seat: wl_seat::WlSeat,
    surface: wl_surface::WlSurface,
}

#[derive(Default)]
struct State {
    pointer: Option<wl_pointer::WlPointer>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    serial: Option<u32>,
    token: Option<String>,
}

enum Slot {
    Untried,
    Unavailable,
    Ready(ManuallyDrop<Box<Activation>>),
}

thread_local! {
    static SLOT: RefCell<Slot> = const { RefCell::new(Slot::Untried) };
}

pub fn track(frame: &eframe::Frame) {
    SLOT.with_borrow_mut(|slot| match slot {
        Slot::Untried => {
            *slot = connect(frame).map_or(Slot::Unavailable, |activation| {
                Slot::Ready(ManuallyDrop::new(Box::new(activation)))
            });
        }
        Slot::Ready(activation) => activation.drain(),
        Slot::Unavailable => {}
    });
}

pub fn release() {
    SLOT.with_borrow_mut(|slot| {
        if let Slot::Ready(activation) = std::mem::replace(slot, Slot::Unavailable) {
            ManuallyDrop::into_inner(activation).release();
        }
    });
}

pub fn activate(token: &str) {
    SLOT.with_borrow_mut(|slot| {
        if let Slot::Ready(activation) = slot {
            activation
                .activation
                .activate(token.into(), &activation.surface);
            let _ = activation.queue.flush();
        }
    });
}

pub fn open(path: &Path) -> io::Result<()> {
    let token = SLOT.with_borrow_mut(|slot| match slot {
        Slot::Ready(activation) => activation.token(),
        _ => None,
    });
    match token {
        Some(token) => spawn(open::commands(path), &token),
        None => open::that_detached(path),
    }
}

#[allow(unsafe_code)]
fn adopt(frame: &eframe::Frame) -> Option<(Connection, wl_surface::WlSurface)> {
    let RawDisplayHandle::Wayland(display) = frame.display_handle().ok()?.as_raw() else {
        return None;
    };
    let RawWindowHandle::Wayland(window) = frame.window_handle().ok()?.as_raw() else {
        return None;
    };
    let (connection, surface) = unsafe {
        (
            Connection::from_backend(Backend::from_foreign_display(
                display.display.as_ptr().cast(),
            )),
            ObjectId::from_ptr(
                wl_surface::WlSurface::interface(),
                window.surface.as_ptr().cast(),
            ),
        )
    };
    let surface = wl_surface::WlSurface::from_id(&connection, surface.ok()?).ok()?;
    Some((connection, surface))
}

fn connect(frame: &eframe::Frame) -> Option<Activation> {
    let (connection, surface) = adopt(frame)?;
    let (globals, mut queue) = registry_queue_init::<State>(&connection).ok()?;
    let handle = queue.handle();
    let activation = globals.bind(&handle, 1..=1, ()).ok()?;
    let seat = globals.bind(&handle, 3..=5, ()).ok()?;
    let mut state = State::default();
    queue.roundtrip(&mut state).ok()?;
    Some(Activation {
        queue,
        state,
        activation,
        seat,
        surface,
    })
}

impl Activation {
    fn drain(&mut self) {
        let _ = self.queue.dispatch_pending(&mut self.state);
    }

    fn token(&mut self) -> Option<String> {
        self.drain();
        let serial = self.state.serial?;
        self.state.token = None;
        let request = self
            .activation
            .get_activation_token(&self.queue.handle(), ());
        request.set_serial(serial, &self.seat);
        request.set_app_id(crate::APP_ID.into());
        request.set_surface(&self.surface);
        request.commit();
        let token = until(TOKEN_WAIT, || self.poll());
        request.destroy();
        let _ = self.queue.flush();
        token
    }

    fn poll(&mut self) -> ControlFlow<Option<String>> {
        if self.read().is_err() {
            return ControlFlow::Break(None);
        }
        match self.state.token.take() {
            Some(token) => ControlFlow::Break(Some(token)),
            None => ControlFlow::Continue(()),
        }
    }

    fn read(&mut self) -> Result<(), WaylandError> {
        self.queue.flush()?;
        if let Some(guard) = self.queue.prepare_read() {
            match guard.read() {
                Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => {}
                other => {
                    other?;
                }
            }
        }
        self.queue
            .dispatch_pending(&mut self.state)
            .map_err(|error| WaylandError::Io(io::Error::other(error)))?;
        Ok(())
    }

    fn release(self) {
        if let Some(pointer) = &self.state.pointer {
            pointer.release();
        }
        if let Some(keyboard) = &self.state.keyboard {
            keyboard.release();
        }
        if self.seat.version() >= 5 {
            self.seat.release();
        }
        self.activation.destroy();
        let _ = self.queue.flush();
    }
}

fn until<T>(limit: Duration, mut step: impl FnMut() -> ControlFlow<Option<T>>) -> Option<T> {
    let deadline = Instant::now() + limit;
    loop {
        if let ControlFlow::Break(value) = step() {
            return value;
        }
        if Instant::now() >= deadline {
            return None;
        }
        thread::sleep(PAUSE);
    }
}

fn spawn(commands: Vec<Command>, token: &str) -> io::Result<()> {
    let mut failure = None;
    for mut command in commands {
        command
            .envs(variables(token))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0);
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                failure.get_or_insert(error);
                continue;
            }
        };
        let exit = until(LAUNCH_WAIT, || match child.try_wait() {
            Ok(None) => ControlFlow::Continue(()),
            Ok(Some(status)) => ControlFlow::Break(Some(Ok(status))),
            Err(error) => ControlFlow::Break(Some(Err(error))),
        });
        match exit {
            None => {
                thread::spawn(move || child.wait());
                return Ok(());
            }
            Some(Ok(status)) if status.success() => return Ok(()),
            Some(Ok(status)) => {
                failure = Some(io::Error::other(format!(
                    "{} failed with {status}",
                    command.get_program().to_string_lossy()
                )));
            }
            Some(Err(error)) => return Err(error),
        }
    }
    Err(failure.unwrap_or_else(|| io::Error::other("no program could open the file")))
}

fn variables(token: &str) -> [(&'static str, &str); 2] {
    [
        ("XDG_ACTIVATION_TOKEN", token),
        ("DESKTOP_STARTUP_ID", token),
    ]
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(
        state: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(capabilities),
        } = event
        else {
            return;
        };
        match (
            capabilities.contains(wl_seat::Capability::Pointer),
            state.pointer.take(),
        ) {
            (true, None) => state.pointer = Some(seat.get_pointer(handle, ())),
            (true, kept) => state.pointer = kept,
            (false, Some(pointer)) => pointer.release(),
            (false, None) => {}
        }
        match (
            capabilities.contains(wl_seat::Capability::Keyboard),
            state.keyboard.take(),
        ) {
            (true, None) => state.keyboard = Some(seat.get_keyboard(handle, ())),
            (true, kept) => state.keyboard = kept,
            (false, Some(keyboard)) => keyboard.release(),
            (false, None) => {}
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_pointer::Event::Button {
            serial,
            state: WEnum::Value(wl_pointer::ButtonState::Pressed),
            ..
        } = event
        {
            state.serial = Some(serial);
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_keyboard::Event::Key {
            serial,
            state: WEnum::Value(wl_keyboard::KeyState::Pressed),
            ..
        } = event
        {
            state.serial = Some(serial);
        }
    }
}

impl Dispatch<xdg_activation_v1::XdgActivationV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &xdg_activation_v1::XdgActivationV1,
        _: xdg_activation_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<xdg_activation_token_v1::XdgActivationTokenV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &xdg_activation_token_v1::XdgActivationTokenV1,
        event: xdg_activation_token_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_activation_token_v1::Event::Done { token } = event {
            state.token = Some(token);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shell(script: &str) -> Command {
        let mut command = Command::new("sh");
        command.arg("-c").arg(script);
        command
    }

    #[test]
    fn passes_the_token_under_both_names() {
        let check = r#"test "$XDG_ACTIVATION_TOKEN" = abc && test "$DESKTOP_STARTUP_ID" = abc"#;
        assert!(spawn(vec![shell(check)], "abc").is_ok());
        assert!(spawn(vec![shell(check)], "xyz").is_err());
    }

    #[test]
    fn tries_the_next_launcher_after_a_failure() {
        let missing = Command::new("zirbe-no-such-launcher");
        assert!(spawn(vec![missing, shell("exit 2"), shell("exit 0")], "t").is_ok());
        assert!(spawn(vec![shell("exit 2")], "t").is_err());
        assert!(spawn(Vec::new(), "t").is_err());
    }

    #[test]
    fn leaves_a_running_launcher_running() {
        let started = Instant::now();
        assert!(spawn(vec![shell("sleep 2")], "t").is_ok());
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn stops_waiting_at_the_limit() {
        let started = Instant::now();
        let token = until::<String>(Duration::from_millis(20), || ControlFlow::Continue(()));
        assert_eq!(token, None);
        assert!(started.elapsed() >= Duration::from_millis(20));
    }

    #[test]
    fn returns_what_arrives_in_time() {
        let mut calls = 0;
        let token = until(TOKEN_WAIT, || {
            calls += 1;
            if calls == 3 {
                ControlFlow::Break(Some("token"))
            } else {
                ControlFlow::Continue(())
            }
        });
        assert_eq!(token, Some("token"));
        assert_eq!(until::<&str>(TOKEN_WAIT, || ControlFlow::Break(None)), None);
    }
}
