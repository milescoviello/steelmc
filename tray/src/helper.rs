use crate::login::AtLogin;
use crate::{instance, login};
use std::io::Result;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

pub fn is_the_only_one(what: &AtLogin) -> Result<bool> {
    let socket = instance::socket_path(what.file);
    let Some(listener) = instance::become_the_only_one(&socket)? else { return Ok(false) };
    std::thread::spawn(move || {
        instance::wait_for_stop(&listener, &socket);
        std::process::exit(0);
    });
    Ok(true)
}

pub fn turn(what: &AtLogin, state: &str) -> Result<String> {
    let (entry, socket) = (login::entry_path(what), instance::socket_path(what.file));
    match state {
        "on" => {
            let program = std::env::current_exe()?;
            login::turn_on(what, &entry, &program)?;
            if !instance::is_running(&socket) {
                let mut started = Command::new(program);
                started.args(what.arguments.split_whitespace());
                started.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
                // a group of its own, so it outlives the terminal or app it was turned on from
                started.process_group(0).spawn()?;
            }
            Ok("On, now and at every login.".to_owned())
        }
        "off" => {
            login::turn_off(&entry)?;
            instance::stop_the_running_one(&socket)?;
            Ok("Off.".to_owned())
        }
        _ => Ok(if instance::is_running(&socket) { "on" } else { "off" }.to_owned()),
    }
}
