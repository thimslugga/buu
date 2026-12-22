//! A shell in a pseudo-terminal, with a screen model of what it draws.
//!
//! `Terminal::spawn` starts a program in a pseudo-terminal. A thread reads its output into a
//! `vt100` parser, and a front end reads the screen with [`Terminal::screen`] and sends
//! keys with [`Terminal::write`]. A second thread writes the keys, so a program that does
//! not read does not hold the front end. The crate knows nothing about the agent or the UI.

use std::io::{Read, Write};
use std::num::NonZeroU16;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};

/// The rows of output that the screen model keeps above the screen.
const SCROLLBACK: usize = 5_000;

/// How long `Drop` waits for the program to end after the hangup.
const HANGUP_WAIT: Duration = Duration::from_millis(300);

/// What can go wrong with a terminal.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("pseudo-terminal: {0}")]
    Pty(String),
    #[error("terminal I/O: {0}")]
    Io(#[from] std::io::Error),
}

/// What the reader thread tells the front end.
#[derive(Default)]
struct Flags {
    /// Output came after the last `take_unread`.
    unread: AtomicBool,
    /// The program has ended and its output is read.
    exited: AtomicBool,
}

/// A program in a pseudo-terminal.
pub struct Terminal {
    parser: Arc<Mutex<vt100::Parser>>,
    /// The keys for the writer thread. A write to the terminal waits when the program
    /// does not read, and the caller is a UI loop.
    keys: std::sync::mpsc::Sender<Vec<u8>>,
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn Child + Send + Sync>,
    flags: Arc<Flags>,
}

/// A size of at least one row and one column.
fn dims(rows: u16, cols: u16) -> (NonZeroU16, NonZeroU16) {
    (
        NonZeroU16::new(rows).unwrap_or(NonZeroU16::MIN),
        NonZeroU16::new(cols).unwrap_or(NonZeroU16::MIN),
    )
}

fn pty_size(rows: u16, cols: u16) -> PtySize {
    PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}

impl Terminal {
    /// Starts `program` with `args` in `cwd`, in a terminal of `rows` by `cols`. `wake` runs
    /// on the reader thread each time output arrives or the program ends.
    ///
    /// # Errors
    ///
    /// Returns an error when the pseudo-terminal cannot be opened or the program cannot start.
    pub fn spawn(
        program: &str,
        args: &[&str],
        cwd: &Path,
        size: (u16, u16),
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, Error> {
        let (rows, cols) = size;
        let pair = native_pty_system()
            .openpty(pty_size(rows, cols))
            .map_err(|e| Error::Pty(e.to_string()))?;
        let mut command = CommandBuilder::new(program);
        command.args(args);
        command.cwd(cwd);
        command.env("TERM", "xterm-256color");
        let child = pair
            .slave
            .spawn_command(command)
            .map_err(|e| Error::Pty(format!("{program}: {e}")))?;
        // The reader sees the end of the output only when no handle to the slave is left.
        drop(pair.slave);
        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| Error::Pty(e.to_string()))?;
        let mut writer = pair
            .master
            .take_writer()
            .map_err(|e| Error::Pty(e.to_string()))?;
        let (keys, typed) = std::sync::mpsc::channel::<Vec<u8>>();
        std::thread::Builder::new()
            .name("buu-term-keys".into())
            .spawn(move || {
                // The loop ends when the terminal is dropped or the program has gone.
                for bytes in typed {
                    if writer
                        .write_all(&bytes)
                        .and_then(|()| writer.flush())
                        .is_err()
                    {
                        break;
                    }
                }
            })?;

        let (r, c) = dims(rows, cols);
        let parser = Arc::new(Mutex::new(vt100::Parser::new(r, c, SCROLLBACK)));
        let flags = Arc::new(Flags::default());
        let (shared, seen) = (parser.clone(), flags.clone());
        std::thread::Builder::new()
            .name("buu-term".into())
            .spawn(move || {
                let mut buf = [0_u8; 8192];
                // A read error is the end of the output: on Linux it is `EIO` once the
                // program has gone.
                while let Ok(n) = reader.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    lock(&shared).process(&buf[..n]);
                    seen.unread.store(true, Ordering::SeqCst);
                    wake();
                }
                seen.exited.store(true, Ordering::SeqCst);
                wake();
            })?;
        Ok(Self {
            parser,
            keys,
            master: pair.master,
            child,
            flags,
        })
    }

    /// Sends bytes to the program, as keys. The call does not wait for the program to
    /// read them.
    ///
    /// # Errors
    ///
    /// Returns an I/O error when the program has gone.
    pub fn write(&self, bytes: &[u8]) -> Result<(), Error> {
        self.keys
            .send(bytes.to_vec())
            .map_err(|_| std::io::Error::from(std::io::ErrorKind::BrokenPipe))?;
        Ok(())
    }

    /// Changes the size of the terminal. The program gets the new size.
    ///
    /// # Errors
    ///
    /// Returns an error when the system refuses the size.
    pub fn resize(&mut self, rows: u16, cols: u16) -> Result<(), Error> {
        self.master
            .resize(pty_size(rows, cols))
            .map_err(|e| Error::Pty(e.to_string()))?;
        let (r, c) = dims(rows, cols);
        lock(&self.parser).set_size(r, c);
        Ok(())
    }

    /// Reads the screen, at the scroll position that [`Terminal::scroll`] set.
    pub fn screen<R>(&self, f: impl FnOnce(&vt100::Screen) -> R) -> R {
        f(lock(&self.parser).screen())
    }

    /// Moves the view up (positive) or down (negative) through the output, by `rows`.
    /// The view stops at the oldest row and at the live screen.
    pub fn scroll(&self, rows: isize) {
        let mut parser = lock(&self.parser);
        let at = parser.screen().scrollback().saturating_add_signed(rows);
        parser.screen_mut().set_scrollback(at);
    }

    /// True once, when output came after the last call.
    pub fn take_unread(&self) -> bool {
        self.flags.unread.swap(false, Ordering::SeqCst)
    }

    /// True when the program has ended.
    pub fn exited(&self) -> bool {
        self.flags.exited.load(Ordering::SeqCst)
    }
}

impl Drop for Terminal {
    /// Sends a hangup to the program and waits a short time for it to end.
    fn drop(&mut self) {
        let _ = self.child.kill();
        let end = Instant::now() + HANGUP_WAIT;
        while Instant::now() < end {
            if !matches!(self.child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

fn lock(parser: &Mutex<vt100::Parser>) -> MutexGuard<'_, vt100::Parser> {
    parser.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    fn here() -> std::path::PathBuf {
        std::env::current_dir().unwrap_or_default()
    }

    fn spawn(program: &str, args: &[&str], size: (u16, u16)) -> Terminal {
        Terminal::spawn(program, args, &here(), size, || {}).unwrap()
    }

    /// Waits until `cond` holds, for at most five seconds.
    fn until(t: &Terminal, cond: impl Fn(&str) -> bool) -> String {
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            let text = t.screen(vt100::Screen::contents);
            if cond(&text) || Instant::now() > end {
                return text;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn output_of_a_program_is_on_the_screen() {
        let t = spawn("sh", &["-c", "printf hi"], (24, 80));
        let text = until(&t, |s| s.contains("hi"));
        assert!(text.contains("hi"), "{text:?}");
    }

    #[test]
    fn keys_reach_the_program() {
        let t = spawn("cat", &[], (24, 80));
        t.write(b"abc\n").unwrap();
        let text = until(&t, |s| s.contains("abc"));
        assert!(text.contains("abc"), "{text:?}");
    }

    #[test]
    fn a_write_returns_when_the_program_does_not_read() {
        // The program reads nothing, so the terminal driver cannot take a megabyte.
        let t = spawn("sh", &["-c", "stty raw; sleep 30"], (24, 80));
        std::thread::sleep(Duration::from_millis(300));
        let (done, wait) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = t.write(&vec![b'x'; 1 << 20]).is_ok();
            let _ = done.send(result);
        });
        assert_eq!(
            wait.recv_timeout(Duration::from_secs(3)),
            Ok(true),
            "the write does not wait for the program"
        );
    }

    #[test]
    fn a_resize_reaches_the_child() {
        let mut t = spawn("sh", &["-c", "sleep 0.5; stty size"], (24, 80));
        t.resize(10, 40).unwrap();
        let text = until(&t, |s| s.contains("10 40"));
        assert!(text.contains("10 40"), "{text:?}");
    }

    #[test]
    fn the_working_directory_is_the_one_given() {
        let dir = std::env::temp_dir();
        let t = Terminal::spawn("sh", &["-c", "pwd"], &dir, (24, 80), || {}).unwrap();
        let name = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let text = until(&t, |s| s.contains(&name));
        assert!(text.contains(&name), "{text:?}");
    }

    #[test]
    fn the_end_of_the_program_shows_and_wakes_the_reader() {
        let woken = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let w = woken.clone();
        let t = Terminal::spawn("sh", &["-c", "exit 0"], &here(), (24, 80), move || {
            w.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        })
        .unwrap();
        let end = Instant::now() + Duration::from_secs(5);
        while !t.exited() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(t.exited());
        assert!(woken.load(std::sync::atomic::Ordering::SeqCst) > 0);
    }

    #[test]
    fn output_sets_the_unread_mark_once() {
        let t = spawn("sh", &["-c", "printf hi"], (24, 80));
        until(&t, |s| s.contains("hi"));
        assert!(t.take_unread());
        assert!(!t.take_unread());
    }

    #[test]
    fn the_view_scrolls_back_through_the_output_and_stays_in_range() {
        let t = spawn("sh", &["-c", "seq 1 100"], (10, 40));
        until(&t, |s| s.contains("100"));
        t.scroll(5);
        assert_eq!(t.screen(vt100::Screen::scrollback), 5);
        t.scroll(100_000);
        assert!(t.screen(vt100::Screen::scrollback) < 100_000);
        t.scroll(-100_000);
        assert_eq!(t.screen(vt100::Screen::scrollback), 0);
    }

    #[test]
    fn a_full_screen_program_can_move_the_cursor_on_the_alternate_screen() {
        let script = r"printf '\033[?1049h\033[2J\033[5;10Hhere\033[1;31mred'; sleep 1";
        let t = spawn("sh", &["-c", script], (24, 80));
        until(&t, |s| s.contains("here"));
        let (alt, row) = t.screen(|s| (s.alternate_screen(), s.contents_between(4, 9, 4, 13)));
        assert!(alt, "the alternate screen is on");
        assert_eq!(row, "here");
        let red = t.screen(|s| s.cell(4, 13).map(vt100::Cell::fgcolor));
        assert_eq!(red, Some(vt100::Color::Idx(1)));
    }

    #[test]
    fn a_missing_program_is_an_error() {
        let result = Terminal::spawn("/no/such/program", &[], &here(), (24, 80), || {});
        assert!(result.is_err());
    }
}
