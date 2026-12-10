use crate::Transport;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// An open `/dev/hidrawN`.
#[derive(Debug)]
pub struct Hidraw {
    file: File,
    path: PathBuf,
}

/// Why a hidraw node couldn't be opened.
#[derive(Debug)]
pub enum OpenError {
    /// The user may not open it: the udev rule is missing.
    Permission(PathBuf),
    /// Another program holds it exclusively.
    Busy(PathBuf),
    /// Anything else, with the system's reason.
    Other(PathBuf, io::Error),
}

impl Hidraw {
    /// Opens a node for reading and writing, without blocking on reads.
    pub fn open(path: &Path) -> Result<Hidraw, OpenError> {
        let file =
            OpenOptions::new().read(true).write(true).custom_flags(libc::O_NONBLOCK).open(path).map_err(|e| match e
                .kind()
            {
                io::ErrorKind::PermissionDenied => OpenError::Permission(path.to_owned()),
                _ => OpenError::Other(path.to_owned(), e),
            })?;
        Ok(Hidraw { file, path: path.to_owned() })
    }

    /// Opens a node and takes an exclusive advisory lock on it, so two programs never talk to the device at once.
    pub fn open_exclusive(path: &Path) -> Result<Hidraw, OpenError> {
        let device = Hidraw::open(path)?;
        // SAFETY: flock on a file descriptor this struct owns.
        if unsafe { libc::flock(device.file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            let e = io::Error::last_os_error();
            return Err(if e.kind() == io::ErrorKind::WouldBlock {
                OpenError::Busy(path.to_owned())
            } else {
                OpenError::Other(path.to_owned(), e)
            });
        }
        Ok(device)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Waits up to `timeout` for something to read; false when nothing came.
    fn readable(&self, timeout: Duration) -> io::Result<bool> {
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let ms = i32::try_from(left.as_micros().div_ceil(1000)).unwrap_or(i32::MAX);
            let mut poll = libc::pollfd { fd: self.file.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            // SAFETY: one valid pollfd for the duration of the call.
            match unsafe { libc::poll(&raw mut poll, 1, ms) } {
                0 => return Ok(false),
                n if n > 0 => return Ok(true),
                _ => {
                    let e = io::Error::last_os_error();
                    if e.kind() != io::ErrorKind::Interrupted {
                        return Err(e);
                    }
                }
            }
        }
    }

    fn feature_ioctl(&self, nr: u64, buf: &mut [u8]) -> io::Result<usize> {
        // _IOC(_IOC_READ | _IOC_WRITE, 'H', nr, len), from linux/hidraw.h
        let request = (3 << 30) | ((buf.len() as u64) << 16) | (u64::from(b'H') << 8) | nr;
        // SAFETY: the kernel reads and writes at most buf.len() bytes, the size encoded in the request.
        let n = unsafe { libc::ioctl(self.file.as_raw_fd(), request as _, buf.as_mut_ptr()) };
        usize::try_from(n).map_err(|_| io::Error::last_os_error())
    }
}

impl Transport for Hidraw {
    fn write(&mut self, report: &[u8]) -> io::Result<()> {
        let n = self.file.write(report)?;
        if n == report.len() {
            Ok(())
        } else {
            Err(io::Error::other(format!("{} took {n} of {} bytes", self.path.display(), report.len())))
        }
    }

    fn read(&mut self, len: usize, timeout: Duration) -> io::Result<Option<Vec<u8>>> {
        if !self.readable(timeout)? {
            return Ok(None);
        }
        let mut buf = vec![0; len];
        match self.file.read(&mut buf) {
            Ok(n) => {
                buf.truncate(n);
                Ok(Some(buf))
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn set_feature(&mut self, report: &[u8]) -> io::Result<()> {
        let mut buf = report.to_vec();
        self.feature_ioctl(0x06, &mut buf).map(|_| ())
    }

    fn get_feature(&mut self, id: u8, len: usize) -> io::Result<Vec<u8>> {
        let mut buf = vec![0; len];
        if let Some(first) = buf.first_mut() {
            *first = id;
        }
        let n = self.feature_ioctl(0x07, &mut buf)?;
        buf.truncate(n);
        Ok(buf)
    }
}

#[cfg(test)]
mod tests {
    use super::{Hidraw, OpenError};
    use crate::Transport;
    use std::path::Path;
    use std::time::Duration;

    #[test]
    fn open_errors_say_why() {
        assert!(matches!(Hidraw::open(Path::new("/nonexistent/hidraw0")), Err(OpenError::Other(..))));
    }

    #[test]
    fn reads_time_out_and_exclusive_locks_conflict() {
        let path = std::env::temp_dir().join(format!("steelmc-hid-fifo-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let c = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).unwrap();
        // SAFETY: a valid path string; a fifo stands in for a device node that never answers.
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        let mut first = Hidraw::open_exclusive(&path).unwrap();
        assert!(matches!(Hidraw::open_exclusive(&path), Err(OpenError::Busy(_))));
        assert_eq!(first.read(64, Duration::from_millis(20)).unwrap(), None);
        first.write(b"\x00\x23").unwrap();
        assert_eq!(first.read(64, Duration::ZERO).unwrap(), Some(b"\x00\x23".to_vec()));
        drop(first);
        std::fs::remove_file(&path).unwrap();
    }
}
