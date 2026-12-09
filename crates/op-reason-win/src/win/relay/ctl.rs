//! The relay's control pipe, `\\.\pipe\op-reason-ssh-relay-ctl-<pid>` (design `2026-12-10-forget-answers-design.md`
//! §4): the settings list the answers the relay remembers and forget them. The pipe has the agent pipe's security (the
//! current user only, no remote client) and SSH never connects to it: a request forwarded with `ssh -A` reaches the
//! agent's pipe, which passes agent messages only. One request per connection, each on a thread of its own; every
//! answer forgotten is an `ssh-forget` record.

use std::io::{Read, Write};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use op_reason_core::log;
use op_reason_core::ssh::ctl::{self, MAX_LINE};
use op_reason_core::ssh::decide::{ProcId, Remembered};
use op_reason_core::ssh::record::{ClientRec, Forget, KeyRec, ProcRec};
use op_reason_core::time;

use super::{Shared, peer, pipe};
use crate::win::procs;

/// Serves the control pipe for the life of the relay. Its first instance is made here, before the thread: a name that
/// another process took leaves the relay without it (an `ssh-relay` `no-control` record).
pub(super) fn start(shared: &Arc<Shared>) {
    let name = ctl::pipe_name(std::process::id());
    let first = match pipe::Server::create(&name, true) {
        Ok(s) => s,
        Err(e) => {
            shared.relay_note("no-control", format!("{name}: {e}"));
            return;
        }
    };
    let shared = Arc::clone(shared);
    let _ = thread::Builder::new().spawn(move || {
        let mut server = first;
        loop {
            let connected = server.accept().is_ok();
            let next = loop {
                match pipe::Server::create(&name, false) {
                    Ok(s) => break s,
                    Err(_) => thread::sleep(Duration::from_secs(1)),
                }
            };
            if connected {
                let s = Arc::clone(&shared);
                let _ = thread::Builder::new().spawn(move || serve(&s, server));
            }
            server = next;
        }
    });
}

/// Reads one request line (at most [`MAX_LINE`] bytes), answers it and closes the connection.
fn serve(shared: &Shared, server: pipe::Server) {
    let by = server.client_pid();
    let mut file = server.into_file();
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    while line.len() < MAX_LINE {
        match file.read(&mut byte) {
            Ok(1) if byte[0] == b'\n' => break,
            Ok(1) => line.push(byte[0]),
            _ => break,
        }
    }
    let now = time::epoch_now();
    let alive = |p: &ProcId| !p.scope.is_empty() || peer::alive(p.pid, p.start);
    let served = {
        let mut st = shared.lock();
        ctl::serve(
            &mut st.book,
            &String::from_utf8_lossy(&line),
            std::process::id(),
            now,
            &alive,
        )
    };
    if !served.forgot.is_empty() {
        let by = by_rec(by);
        for r in &served.forgot {
            shared.record(log::line(&record(
                shared,
                r,
                &by,
                served.all,
                &served.from,
                &served.caller,
            )));
        }
        // a request that waits finds no answer now and takes its turn
        shared.turn.notify_all();
    }
    let mut reply = served.reply.render().into_bytes();
    reply.push(b'\n');
    let _ = file.write_all(&reply);
    // the reply is read before the instance goes
    let _ = file.sync_all();
}

/// The process that connected.
fn by_rec(pid: Option<u32>) -> ClientRec {
    let Some(pid) = pid else {
        return ClientRec::default();
    };
    let exe = procs::image_path(pid)
        .or_else(|| {
            procs::snapshot()
                .into_iter()
                .find(|p| p.pid == pid)
                .map(|p| p.exe)
        })
        .unwrap_or_default();
    ClientRec {
        pid,
        exe,
        cmd: String::new(),
    }
}

/// The `ssh-forget` record of one answer.
fn record(
    shared: &Shared,
    r: &Remembered,
    by: &ClientRec,
    all: bool,
    from: &str,
    caller: &str,
) -> Forget {
    let now = time::now();
    let a = &r.about;
    Forget {
        v: 1,
        id: shared.new_id(),
        event: "ssh-forget",
        time: now.iso,
        epoch: now.epoch,
        decision: r.decision.id.clone(),
        answer: r.decision.answer.as_str().to_owned(),
        covers: r.covers.iter().map(|c| c.as_str().to_owned()).collect(),
        answered: r.decision.at,
        all,
        from: from.to_owned(),
        caller: caller.to_owned(),
        by: by.clone(),
        key: KeyRec {
            fp: a.key.clone(),
            comment: a.comment.clone(),
            kind: None,
        },
        rule: a.rule.clone(),
        root: a.root.as_ref().map(|p| ProcRec {
            pid: p.pid,
            start: 0,
            name: p.name.clone(),
            cmd: String::new(),
        }),
        client: a.client.as_ref().map(|p| ClientRec {
            pid: p.pid,
            exe: p.name.clone(),
            cmd: String::new(),
        }),
        reason: a.reason.clone(),
        distro: a.distro.clone(),
    }
}
