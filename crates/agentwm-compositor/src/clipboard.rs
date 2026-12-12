//! Clipboards for agents: an agent's own (its seat's) and, with the user's permission, the
//! user's. Text only.

use std::{
    io::{Read, Write},
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    sync::Arc,
    time::{Duration, Instant},
};

use smithay::{
    input::Seat,
    wayland::selection::data_device::{
        SelectionRequestError, current_data_device_selection_userdata,
        request_data_device_client_selection, set_data_device_selection,
    },
};

use crate::state::State;

/// Text types offered and asked for, most preferred first.
const MIMES: [&str; 4] = [
    "text/plain;charset=utf-8",
    "UTF8_STRING",
    "text/plain",
    "STRING",
];
/// How long the program holding the clipboard has to hand it over.
const WAIT: Duration = Duration::from_millis(500);
/// Clipboard text longer than this is cut.
const MAX: usize = 1 << 20;

impl State {
    /// The text on `seat`'s clipboard.
    pub fn read_clipboard(&mut self, seat: &Seat<State>) -> Result<String, String> {
        if let Some(text) = current_data_device_selection_userdata(seat) {
            return Ok(text.to_string());
        }
        for mime in MIMES {
            let (reader, writer) = pipe().map_err(|e| e.to_string())?;
            match request_data_device_client_selection(seat, mime.into(), writer) {
                Ok(()) => {
                    // The program writes into the pipe itself once it hears the request.
                    let _ = self.display_handle.flush_clients();
                    return read_for(reader, WAIT);
                }
                Err(SelectionRequestError::NoSelection) => {
                    return Err("the clipboard is empty".into());
                }
                Err(_) => continue,
            }
        }
        Err("the clipboard holds no text".into())
    }

    /// Puts `text` on `seat`'s clipboard; agentwm hands it to whoever pastes.
    pub fn write_clipboard(&mut self, seat: &Seat<State>, text: String) {
        let text: Arc<str> = text.into();
        set_data_device_selection(
            &self.display_handle,
            seat,
            MIMES.iter().map(|m| m.to_string()).collect(),
            text,
        );
    }
}

/// Reads `reader` to its end, for at most `wait`.
/// A pipe whose reading end does not block.
fn pipe() -> std::io::Result<(std::fs::File, OwnedFd)> {
    let mut fds = [0; 2];
    // SAFETY: pipe2 fills two descriptors that we then own.
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: both were just opened and belong to no one else.
    let (reader, writer) = unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) };
    // SAFETY: fcntl on a descriptor we own.
    unsafe {
        let flags = libc::fcntl(fds[0], libc::F_GETFL);
        libc::fcntl(fds[0], libc::F_SETFL, flags | libc::O_NONBLOCK);
    }
    Ok((reader.into(), writer))
}

fn read_for(mut reader: std::fs::File, wait: Duration) -> Result<String, String> {
    let fd = reader.as_raw_fd();
    let deadline = Instant::now() + wait;
    let mut out = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("the program holding the clipboard did not hand it over".into());
        }
        let mut poll = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one valid pollfd.
        unsafe { libc::poll(&mut poll, 1, left.as_millis() as i32) };
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                out.extend_from_slice(&chunk[..n]);
                if out.len() >= MAX {
                    out.truncate(MAX);
                    break;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

/// Writes clipboard text agentwm holds to a program pasting it, off the event loop.
pub fn hand_over(text: Arc<str>, fd: std::os::fd::OwnedFd) {
    std::thread::spawn(move || {
        let mut file = std::fs::File::from(fd);
        let _ = file.write_all(text.as_bytes());
    });
}
