//! R-10: standalone UI ownership model. No Rune, plugin, OS handle or audio callback.
//! rustc --edition=2024 --test experimental/rune/probes/editor.rs -o /tmp/opencode/editor-test

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::mpsc;
use std::thread::{self, ThreadId};

type Id = u32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Session(Id, u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Checkout(Id, u64);

// The collector owns this unique stand-in; it can notify but cannot drop the UI.
struct Processor {
    token: Checkout,
    releases: mpsc::Sender<Checkout>,
}

impl Drop for Processor {
    fn drop(&mut self) {
        self.releases.send(self.token).unwrap();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Released {
    Gui(Session),
    Parent(Session),
    Instance(Id),
}

use Released::*;

// Rc makes every resource and the owning service !Send + !Sync. Observe actual
// destruction, including early returns, rather than tracing intended close calls.
type Trace = Rc<RefCell<Vec<Released>>>;

struct Resource(ThreadId, Trace, Released);

impl Drop for Resource {
    fn drop(&mut self) {
        assert_eq!(thread::current().id(), self.0);
        self.1.borrow_mut().push(self.2);
    }
}

// Fields drop in declaration order. A plugin-owned floating GUI has no host parent.
struct Editor {
    key: Session,
    _gui: Resource,
    _parent: Option<Resource>,
}

struct Device {
    editor: Option<Editor>,
    _instance: Resource,
    checkout: Option<Checkout>,
    removing: bool,
}

enum Mode {
    Embedded,
    Floating,
    FailAttach,
    Unsupported,
}

#[derive(Default)]
struct Ui {
    devices: BTreeMap<Id, Device>,
    serial: u64,
    trace: Trace,
}

impl Ui {
    fn resource(&self, event: Released) -> Resource {
        Resource(thread::current().id(), self.trace.clone(), event)
    }

    fn insert(&mut self, id: Id) {
        assert!(!self.devices.contains_key(&id));
        self.devices.insert(
            id,
            Device {
                editor: None,
                _instance: self.resource(Instance(id)),
                checkout: None,
                removing: false,
            },
        );
    }

    fn current(&self, id: Id) -> Option<Session> {
        Some(self.devices.get(&id)?.editor.as_ref()?.key)
    }

    // One negotiated attempt. An error leaves the device available for generic controls.
    fn open(&mut self, id: Id, mode: Mode) -> Result<Session, &'static str> {
        if self.devices.get(&id).is_none_or(|d| d.removing) {
            return Err("unavailable");
        }
        if let Some(key) = self.current(id) {
            return Ok(key);
        }
        if matches!(mode, Mode::Unsupported) {
            return Err("generic only");
        }
        self.serial += 1;
        let key = Session(id, self.serial);
        let editor = Editor {
            key,
            _gui: self.resource(Gui(key)),
            _parent: (!matches!(mode, Mode::Floating)).then(|| self.resource(Parent(key))),
        };
        if matches!(mode, Mode::FailAttach) {
            return Err("attach failed");
        }
        self.devices.get_mut(&id).unwrap().editor = Some(editor);
        Ok(key)
    }

    // Delayed UI actions refer to a specific opening, not just a stable document ID.
    fn close(&mut self, key: Session) {
        if self.current(key.0) == Some(key) {
            self.devices.get_mut(&key.0).unwrap().editor = None;
        }
    }

    fn checkout(&mut self, id: Id, tx: &mpsc::Sender<Checkout>) -> Processor {
        let device = self.devices.get_mut(&id).unwrap();
        assert!(!device.removing && device.checkout.is_none());
        self.serial += 1;
        let token = Checkout(id, self.serial);
        device.checkout = Some(token);
        Processor {
            token,
            releases: tx.clone(),
        }
    }

    fn remove(&mut self, id: Id) {
        if let Some(device) = self.devices.get_mut(&id) {
            device.removing = true;
            device.editor = None;
            if device.checkout.is_none() {
                self.devices.remove(&id);
            }
        }
    }

    // A collector may send a retirement notice; only the UI may act on it.
    fn poll(&mut self, rx: &mpsc::Receiver<Checkout>) {
        for token in rx.try_iter() {
            let Some(device) = self.devices.get_mut(&token.0) else {
                continue;
            };
            if device.checkout != Some(token) {
                continue;
            }
            device.checkout = None;
            if device.removing {
                self.devices.remove(&token.0);
            }
        }
    }
}

#[test]
fn duplicate_open_and_late_close_do_not_affect_reopen_or_neighbor() {
    let mut ui = Ui::default();
    ui.insert(1);
    ui.insert(2);
    let first = ui.open(1, Mode::Embedded).unwrap();
    assert_eq!(ui.open(1, Mode::Embedded), Ok(first));
    let other = ui.open(2, Mode::Floating).unwrap();
    ui.close(first);
    ui.close(first);
    let next = ui.open(1, Mode::Embedded).unwrap();
    ui.close(first);
    assert_ne!(first, next);
    assert_eq!(ui.current(1), Some(next));
    assert_eq!(ui.current(2), Some(other));
    ui.remove(2);
    assert_eq!(
        *ui.trace.borrow(),
        [Gui(first), Parent(first), Gui(other), Instance(2)]
    );
}

#[test]
fn partial_open_rolls_back_before_retry() {
    let mut ui = Ui::default();
    ui.insert(5);
    assert_eq!(ui.open(5, Mode::Unsupported), Err("generic only"));
    assert!(ui.trace.borrow().is_empty());
    assert_eq!(ui.open(5, Mode::FailAttach), Err("attach failed"));
    assert_eq!(ui.current(5), None);
    let failed = Session(5, 1);
    assert_eq!(*ui.trace.borrow(), [Gui(failed), Parent(failed)]);
    let retry = ui.open(5, Mode::Floating).unwrap();
    ui.close(failed);
    assert_eq!(ui.current(5), Some(retry));
}

#[test]
fn removal_closes_gui_now_but_waits_for_matching_processor_retirement() {
    let mut ui = Ui::default();
    let (tx, rx) = mpsc::channel();
    ui.insert(7);
    let previous = ui.checkout(7, &tx);
    let stale = previous.token;
    drop(previous);
    ui.poll(&rx);
    let active = ui.checkout(7, &tx);
    let key = ui.open(7, Mode::Embedded).unwrap();
    ui.remove(7);
    tx.send(stale).unwrap();
    ui.poll(&rx);
    assert_eq!(ui.current(7), None);
    assert_eq!(ui.open(7, Mode::Embedded), Err("unavailable"));
    assert_eq!(*ui.trace.borrow(), [Gui(key), Parent(key)]);

    // Test synchronization only; this thread never owns a UI resource.
    let receipt = active.token;
    thread::spawn(move || drop(active)).join().unwrap();
    assert_eq!(*ui.trace.borrow(), [Gui(key), Parent(key)]);
    ui.poll(&rx);
    assert!(!ui.devices.contains_key(&7));
    ui.remove(7);
    assert_eq!(*ui.trace.borrow(), [Gui(key), Parent(key), Instance(7)]);
    ui.insert(7); // Undo restores the same document ID.
    let restored = ui.open(7, Mode::Embedded).unwrap();
    tx.send(receipt).unwrap();
    ui.poll(&rx);
    ui.close(key);
    assert_eq!(ui.current(7), Some(restored));
}

#[test]
fn shutdown_after_retirement_drops_open_gui_before_parent_and_instance() {
    let mut ui = Ui::default();
    let trace = ui.trace.clone();
    ui.insert(3);
    let key = ui.open(3, Mode::Embedded).unwrap();
    let (tx, rx) = mpsc::channel();
    drop(ui.checkout(3, &tx));
    ui.poll(&rx);
    assert!(ui.devices[&3].checkout.is_none());
    assert!(trace.borrow().is_empty());
    drop(ui);
    assert_eq!(*trace.borrow(), [Gui(key), Parent(key), Instance(3)]);
}
