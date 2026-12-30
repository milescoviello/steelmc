use std::io::{ErrorKind, Read, Result, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};

const STOP: &[u8; 4] = b"stop";

pub fn socket_path(name: &str) -> PathBuf {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty());
    runtime.map_or_else(|| PathBuf::from("/tmp"), PathBuf::from).join(format!("{name}.sock"))
}

fn nobody_listens(e: &std::io::Error) -> bool {
    matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused)
}

pub fn become_the_only_one(socket: &Path) -> Result<Option<UnixListener>> {
    match UnixListener::bind(socket) {
        Err(e) if e.kind() == ErrorKind::AddrInUse => {}
        bound => return bound.map(Some),
    }
    match UnixStream::connect(socket) {
        Ok(_) => Ok(None),
        Err(e) if nobody_listens(&e) => {
            std::fs::remove_file(socket)?;
            UnixListener::bind(socket).map(Some)
        }
        Err(e) => Err(e),
    }
}

pub fn wait_for_stop(listener: &UnixListener, socket: &Path) {
    for mut asked in listener.incoming().flatten() {
        let mut said = [0; STOP.len()];
        if asked.read_exact(&mut said).is_ok() && said == *STOP {
            let _ = std::fs::remove_file(socket);
            return;
        }
    }
}

pub fn is_running(socket: &Path) -> bool {
    UnixStream::connect(socket).is_ok()
}

pub fn stop_the_running_one(socket: &Path) -> Result<bool> {
    match UnixStream::connect(socket) {
        Ok(mut running) => {
            running.write_all(STOP)?;
            // it hangs up once its socket is gone, so a new one can start right after this
            running.read_to_end(&mut Vec::new())?;
            Ok(true)
        }
        Err(e) if nobody_listens(&e) => Ok(false),
        Err(e) => Err(e),
    }
}
