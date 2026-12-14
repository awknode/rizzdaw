//! One nonblocking worker per opt-in session. No sockets, files, parsers or
//! channels are reachable from audio. The UI owns the only command consumer.
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::proposals::Review;
use super::protocol::{Command, busy, error, invalid};
use crate::Session;

const MAX_LINE: usize = 16384;
const TIMEOUT: Duration = Duration::from_millis(750);
const LIFETIME: Duration = Duration::from_secs(60 * 30);
const START_ERROR: &str = "Could not start a local link. Check loopback access.";

struct Pending {
    since: Instant,
    command: Command,
    reply: mpsc::SyncSender<Value>,
    live: Arc<AtomicBool>,
}

pub(super) struct Server {
    worker: Option<JoinHandle<()>>,
    quit: Arc<AtomicBool>,
    inbox: mpsc::Receiver<Pending>,
    ready_since: Option<Instant>,
    epoch: u64,
    project: Option<PathBuf>,
    expires: Instant,
    pub allow: bool,
    pub review: Option<Review>,
}

impl Server {
    /// A v1 bearer permits status and optionally playback, never proposals.
    pub fn start(session: &Session, path: &Path, allow: bool) -> Result<Self, &'static str> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| START_ERROR)?;
        listener.set_nonblocking(true).map_err(|_| START_ERROR)?;
        let port = listener.local_addr().map_err(|_| START_ERROR)?.port();
        if port < 1024 {
            return Err(START_ERROR);
        }
        let token = uuid::Uuid::new_v4().simple().to_string();
        super::pairing::save(&session.paths, path, port, &token)?;
        let expires = Instant::now() + LIFETIME;
        let (tx, inbox) = mpsc::sync_channel(1);
        let quit = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&quit);
        let worker = thread::Builder::new()
            .name("agent-link".into())
            .spawn(move || {
                let mut clients = Vec::new();
                while !stop.load(Ordering::Acquire) && Instant::now() < expires {
                    for _ in 0..8 {
                        match listener.accept() {
                            Ok((stream, addr)) => {
                                if clients.len() < 8
                                    && addr.ip() == Ipv4Addr::LOCALHOST
                                    && stream.set_nonblocking(true).is_ok()
                                {
                                    clients.push(Client::new(stream));
                                }
                            }
                            Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                            Err(e)
                                if matches!(
                                    e.kind(),
                                    ErrorKind::Interrupted | ErrorKind::ConnectionAborted
                                ) =>
                            {
                                continue;
                            }
                            Err(_) => return,
                        }
                    }
                    clients.retain_mut(|client| client.poll(&tx, &token, allow));
                    thread::park_timeout(Duration::from_millis(10));
                }
            })
            .map_err(|_| START_ERROR)?;
        Ok(Self {
            worker: Some(worker),
            quit,
            inbox,
            ready_since: None,
            epoch: session.studio_epoch(),
            project: session.project_path().map(Path::to_owned),
            expires,
            allow,
            review: None,
        })
    }

    // Preserve the original loopback regression harness for local review and
    // audition. This constructor is absent from shipped desktop binaries.
    #[cfg(test)]
    pub(super) fn review_fixture(session: &Session, path: &Path) -> Result<Self, &'static str> {
        let mut server = Self::start(session, path, false)?;
        server.review = Some(Review::paired(server.expires));
        Ok(server)
    }

    pub fn active(&self, session: &Session) -> bool {
        session.studio_epoch() == self.epoch
            && session.project_path() == self.project.as_deref()
            && Instant::now() < self.expires
            && self.worker.as_ref().is_some_and(|w| !w.is_finished())
    }

    pub fn minutes_left(&self) -> u64 {
        self.expires
            .saturating_duration_since(Instant::now())
            .as_secs()
            .div_ceil(60)
            .max(1)
    }

    /// Run after local input (including Disconnect), before end_frame flush.
    /// A connection opened before or during an interruption is never resumed.
    pub fn poll(&mut self, session: &mut Session, ready: bool) {
        if let Some(review) = &mut self.review {
            review.refresh(session);
        }
        if ready {
            self.ready_since.get_or_insert_with(Instant::now);
        } else {
            self.ready_since = None;
        }
        let Ok(p) = self.inbox.try_recv() else { return };
        let result = if !p.live.swap(false, Ordering::AcqRel)
            || self.ready_since.is_none_or(|start| p.since < start)
            || !self.active(session)
            || p.since.elapsed() >= TIMEOUT
        {
            busy()
        } else {
            match p.command {
                Command::Playback(command) => command.execute(session, self.allow),
                Command::Proposal(request) => match &mut self.review {
                    Some(review) => review.execute(session, request),
                    None => error("proposals_denied", "Clip proposals are not enabled."),
                },
            }
        };
        let _ = p.reply.try_send(result);
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.quit.store(true, Ordering::Release);
        self.review = None;
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
            let _ = worker.join();
        }
    }
}

struct Client {
    stream: TcpStream,
    since: Instant,
    line: Vec<u8>,
    proposal: Option<Command>,
    input_closed: bool,
    reply: Option<mpsc::Receiver<Value>>,
    live: Arc<AtomicBool>,
}

impl Drop for Client {
    fn drop(&mut self) {
        self.live.store(false, Ordering::Release);
    }
}

impl Client {
    fn new(stream: TcpStream) -> Self {
        Self {
            stream,
            since: Instant::now(),
            line: Vec::new(),
            proposal: None,
            input_closed: false,
            reply: None,
            live: Arc::new(AtomicBool::new(true)),
        }
    }

    /// Keep only incomplete connections. Timers are absolute, including all
    /// partial reads and the wait for the UI. Never retry an action.
    fn poll(&mut self, tx: &mpsc::SyncSender<Pending>, token: &str, allow: bool) -> bool {
        if self.since.elapsed() >= TIMEOUT {
            // Once claimed by the UI we cannot promise the action didn't
            // happen. Prefer its answer; otherwise close without a verdict.
            if !self.live.swap(false, Ordering::AcqRel) {
                if let Some(rx) = &self.reply
                    && let Ok(value) = rx.try_recv()
                {
                    return self.finish(value);
                }
                return false;
            }
            return self.finish(error("timeout", "Link request expired."));
        }
        if let Some(rx) = &self.reply {
            return match rx.try_recv() {
                Ok(value) => self.finish(value),
                Err(mpsc::TryRecvError::Disconnected) => false,
                Err(mpsc::TryRecvError::Empty) => {
                    self.input_closed
                        || matches!(self.stream.peek(&mut [0]), Err(e) if e.kind() == ErrorKind::WouldBlock)
                }
            };
        }
        // The opt-in proposal protocol requires a write half-close. Until EOF
        // a trailing byte may still arrive in another TCP packet. No proposal
        // can enter the UI inbox before this check. Playback v1 stays LF-only.
        if self.proposal.is_some() {
            match self.stream.read(&mut [0]) {
                Ok(0) => {
                    self.input_closed = true;
                    let Some(command) = self.proposal.take() else {
                        return false;
                    };
                    return self.dispatch(tx, command);
                }
                Ok(_) => return self.finish(invalid()),
                Err(e) => return e.kind() == ErrorKind::WouldBlock,
            }
        }
        let mut buf = [0; MAX_LINE];
        let n = match self.stream.read(&mut buf[..MAX_LINE - self.line.len()]) {
            Ok(0) => return false,
            Ok(n) => n,
            Err(e) => return e.kind() == ErrorKind::WouldBlock,
        };
        self.line.extend_from_slice(&buf[..n]);
        match self.line.iter().position(|c| *c == b'\n') {
            None if self.line.len() < MAX_LINE => return true,
            Some(i) if i + 1 == self.line.len() => (),
            _ => return self.finish(invalid()),
        }
        let command = match Command::parse(&self.line, token, allow) {
            Ok(c) => c,
            Err(e) => return self.finish(e),
        };
        if matches!(command, Command::Proposal(_)) {
            self.proposal = Some(command);
            return true;
        }
        self.dispatch(tx, command)
    }

    fn dispatch(&mut self, tx: &mpsc::SyncSender<Pending>, command: Command) -> bool {
        let (reply, rx) = mpsc::sync_channel(1);
        let p = Pending {
            since: self.since,
            command,
            reply,
            live: Arc::clone(&self.live),
        };
        if tx.try_send(p).is_err() {
            return self.finish(busy());
        }
        self.reply = Some(rx);
        true
    }

    fn finish(&mut self, result: Value) -> bool {
        let line = format!("{result}\n");
        if line.len() <= MAX_LINE {
            let _ = self.stream.write_all(line.as_bytes());
        }
        false
    }
}
