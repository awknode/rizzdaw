//! Transport only. Keep the committed workspace untouched during capture;
//! WS15 owns panel identity, target selection, preview and atomic admission.
//! Discard the preview on Restore or a rejected Release. A Release is a
//! one-shot proposal, never permission to mutate without rechecking the model.
//!
//! Rune be41145: `Drag::screen_point()` (not the private `screen` field)
//! uses `inner_position + round(view_point * env.scale)`. Use live
//! `WindowHandle::placement()` or `on_placement`'s **content_position**;
//! SavedPlacement loses it. Pair with the destination's `cx.window_size()`
//! and `cx.env().scale` after zoom. Do not use the outer frame, the source
//! DPI or the unzoomed `WindowPlacement::scale` as the input scale.
//!
//! Neither a desktop origin on Wayland nor a frontmost-window query is
//! exposed. Use `on_payload_hover` / `on_payload_drop_as` target window
//! points when Rune routes a typed payload. Never infer a desktop origin
//! from a monitor or use a previous hover as a release. If Rune cannot
//! route across hosts, use an explicit menu destination. Source drag-end
//! only cancels a still-live token; it must not commit a second time.

use std::sync::atomic::{AtomicU64, Ordering};

// Main plus the workspace model's eight floating roots. No history of
// previous generations, pointer samples, or drag payloads is retained.
const MAX_WINDOWS: usize = 9;

/// Physical content origin and extent, both in desktop pixels.
pub type Desktop = ((i32, i32), (u32, u32));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub id: u64,
    generation: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capture {
    pub source: Window,
    pub item: u64,
    pub revision: u64,
    pub token: Token,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Local {
    pub window: Window,
    pub point: [f32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use = "apply or clear the corresponding workspace preview"]
pub enum Outcome {
    Ignored,
    Preview(Capture, Option<Local>),
    Release(Capture, Local),
    Restore(Capture),
}

/// Never reuse a generation or token, even if Studio was reconstructed.
fn serial() -> Option<u64> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .ok()
}

impl Token {
    // Rune keeps four f32 scratch values on the captured Drag. Four exact
    // 16-bit integers survive rebuilds; a u64 cast to f32 would alias.
    fn scratch(self) -> [f32; 4] {
        [0, 16, 32, 48].map(|shift| ((self.0 >> shift) & 0xffff) as f32)
    }

    fn read(words: [f32; 4]) -> Option<Self> {
        let mut n = 0;
        for (i, word) in words.into_iter().enumerate() {
            if !(0.0..=65535.).contains(&word) || word.fract() != 0. {
                return None;
            }
            n |= (word as u64) << (i * 16);
        }
        (n != 0).then_some(Self(n))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Client {
    size: (f32, f32),
    scale: f32,
    desktop: Option<Desktop>,
}

impl Client {
    /// None for a hidden/minimized host or a mismatched resize/DPI sample.
    /// A valid client without desktop coordinates still accepts local input.
    pub fn new(size: (f32, f32), scale: f32, desktop: Option<Desktop>) -> Option<Self> {
        if ![size.0, size.1, scale]
            .into_iter()
            .all(|n| n.is_finite() && n > 0.)
        {
            return None;
        }
        if let Some((_, (width, height))) = desktop {
            for (points, pixels) in [(size.0, width), (size.1, height)] {
                if pixels == 0
                    || (f64::from(points) * f64::from(scale) - f64::from(pixels)).abs() > 1.
                {
                    return None;
                }
            }
        }
        Some(Self {
            size,
            scale,
            desktop,
        })
    }

    fn contains(self, [x, y]: [f32; 2]) -> bool {
        (0.0..self.size.0).contains(&x) && (0.0..self.size.1).contains(&y)
    }

    fn project(self, (sx, sy): (i32, i32)) -> Option<[f32; 2]> {
        let ((ox, oy), (w, h)) = self.desktop?;
        let x = i64::from(sx) - i64::from(ox);
        let y = i64::from(sy) - i64::from(oy);
        if !(0..i64::from(w)).contains(&x) || !(0..i64::from(h)).contains(&y) {
            return None;
        }
        let point = [x as f32 / self.scale, y as f32 / self.scale];
        self.contains(point).then_some(point)
    }
}

struct Host {
    window: Window,
    key: Box<str>,
    client: Option<Client>,
}

#[derive(Default)]
pub struct Transfer {
    hosts: [Option<Host>; MAX_WINDOWS],
    active: Option<Capture>,
    over: Option<Window>,
}

impl Transfer {
    /// Register once at admission. Capture the returned stamp in callbacks;
    /// do not resolve a delayed callback against a new host by slot alone.
    pub fn open(&mut self, id: u64, key: &str) -> Option<Window> {
        if key.is_empty()
            || key.len() > 128
            || self
                .hosts
                .iter()
                .flatten()
                .any(|h| h.window.id == id || &*h.key == key)
        {
            return None;
        }
        let slot = self.hosts.iter_mut().find(|h| h.is_none())?;
        let window = Window {
            id,
            generation: serial()?,
        };
        *slot = Some(Host {
            window,
            key: key.into(),
            client: None,
        });
        Some(window)
    }

    pub fn matches(&self, window: Window, key: Option<&str>) -> bool {
        self.hosts
            .iter()
            .flatten()
            .any(|h| h.window == window && Some(&*h.key) == key)
    }

    fn client(&self, window: Window) -> Option<Client> {
        self.hosts
            .iter()
            .flatten()
            .find(|h| h.window == window)?
            .client
    }

    /// Replace, never merge with a stale placement. Pass None on visibility
    /// loss; refresh moved/rescaled clients before routing a release.
    pub fn update(&mut self, window: Window, client: Option<Client>) -> Outcome {
        let Some(host) = self.hosts.iter_mut().flatten().find(|h| h.window == window) else {
            return Outcome::Ignored;
        };
        host.client = client;
        if client.is_none() {
            self.interrupt(window)
        } else {
            Outcome::Ignored
        }
    }

    pub fn close(&mut self, window: Window) -> Outcome {
        let Some(slot) = self
            .hosts
            .iter_mut()
            .find(|h| h.as_ref().is_some_and(|h| h.window == window))
        else {
            return Outcome::Ignored;
        };
        *slot = None;
        self.interrupt(window)
    }

    /// Call on native focus/capture loss, before rotating a host, or when
    /// the source becomes inaccessible. Unrelated windows cannot cancel it.
    pub fn interrupt(&mut self, window: Window) -> Outcome {
        match self.active {
            Some(c) if c.source == window || self.over == Some(window) => self.cancel(c.token),
            _ => Outcome::Ignored,
        }
    }

    pub fn begin(&mut self, source: Window, item: u64, revision: u64) -> Option<Capture> {
        self.client(source)?;
        if self.active.is_some() {
            return None;
        }
        let capture = Capture {
            source,
            item,
            revision,
            token: Token(serial()?),
        };
        self.active = Some(capture);
        Some(capture)
    }

    pub fn cancel(&mut self, token: Token) -> Outcome {
        let Some(c) = self.active.take_if(|c| c.token == token) else {
            return Outcome::Ignored;
        };
        self.over = None;
        Outcome::Restore(c)
    }

    fn route(
        &mut self,
        token: Token,
        revision: u64,
        local: Option<Local>,
        release: bool,
    ) -> Outcome {
        let Some(c) = self.active.filter(|c| c.token == token) else {
            return Outcome::Ignored;
        };
        if revision != c.revision {
            return self.cancel(token);
        }
        if !release {
            self.over = local.map(|p| p.window);
            return Outcome::Preview(c, local);
        }
        self.active = None;
        self.over = None;
        match local {
            Some(point) => Outcome::Release(c, point),
            None => Outcome::Restore(c),
        }
    }

    pub fn desktop(
        &mut self,
        source: Window,
        token: Token,
        revision: u64,
        screen: (i32, i32),
        release: bool,
    ) -> Outcome {
        if !self
            .active
            .is_some_and(|c| c.source == source && c.token == token)
        {
            return Outcome::Ignored;
        }
        // A visible client with no desktop origin may cover the proposed
        // destination. Only Rune-routed local points are unambiguous then.
        if self
            .hosts
            .iter()
            .flatten()
            .any(|host| host.client.is_some_and(|client| client.desktop.is_none()))
        {
            return self.route(token, revision, None, release);
        }
        let mut hits = self.hosts.iter().flatten().filter_map(|h| {
            Some(Local {
                window: h.window,
                point: h.client?.project(screen)?,
            })
        });
        let first = hits.next();
        let unique = if hits.next().is_none() { first } else { None };
        self.route(token, revision, unique, release)
    }

    /// For an event delivered by Rune to the receiving host itself. Pass
    /// `event.point().map(|p| [p.window_x, p.window_y])` on payload hover
    /// and the drop's own window point on release. Ignore late Leave events.
    pub fn local(
        &mut self,
        receiver: Window,
        token: Token,
        revision: u64,
        point: Option<[f32; 2]>,
        release: bool,
    ) -> Outcome {
        let Some(client) = self.client(receiver) else {
            return Outcome::Ignored;
        };
        if point.is_none() && !release && self.over != Some(receiver) {
            return Outcome::Ignored;
        }
        let local = point.filter(|p| client.contains(*p)).map(|point| Local {
            window: receiver,
            point,
        });
        self.route(token, revision, local, release)
    }
}

#[cfg(feature = "workspace-experimental")]
impl Client {
    pub fn from_rune(
        size: (f32, f32),
        scale: f32,
        placement: Option<rune::WindowPlacement>,
    ) -> Option<Self> {
        if placement.is_some_and(|p| p.minimized || !p.scale.is_finite() || p.scale <= 0.) {
            return None;
        }
        Self::new(
            size,
            scale,
            placement.map(|p| (p.content_position, p.content_size)),
        )
    }
}

#[cfg(feature = "workspace-experimental")]
impl Transfer {
    /// UI thread only. Pass the last view's logical size and effective scale.
    /// Visibility loss is delivered separately by SharedWindowSpec::on_visibility.
    pub fn refresh(
        &mut self,
        window: Window,
        handle: &rune::WindowHandle,
        size: (f32, f32),
        scale: f32,
    ) -> Outcome {
        if !self.matches(window, Some(handle.key())) {
            return Outcome::Ignored;
        }
        if handle.is_closed() {
            return self.close(window);
        }
        if !handle.is_ready() || handle.is_minimized() == Some(true) {
            return self.update(window, None);
        }
        self.update(window, Client::from_rune(size, scale, handle.placement()))
    }

    /// Alternative transport: Rune's receiving payload handler supplies
    /// window coordinates even when the host cannot sample desktop pixels.
    #[allow(
        dead_code,
        reason = "typed payload hosts can opt in; the Devices grip uses native capture"
    )]
    pub fn payload(
        &mut self,
        receiver: Window,
        token: Token,
        revision: u64,
        point: Option<rune::PointerEvent>,
        release: bool,
        tx: &rune::Tx,
    ) -> Outcome {
        if !self.matches(receiver, tx.window_key()) {
            return Outcome::Ignored;
        }
        self.local(
            receiver,
            token,
            revision,
            point.map(|p| [p.window_x, p.window_y]),
            release,
        )
    }

    /// Call from the source grip's `on_drag`. Reserves `data_rect` on this
    /// grip. With no desktop origin only source-local routing is possible.
    pub fn drag(
        &mut self,
        source: Window,
        item: u64,
        revision: u64,
        d: &mut rune::Drag,
        tx: &rune::Tx,
    ) -> Outcome {
        if !self.matches(source, tx.window_key()) {
            return Outcome::Ignored;
        }
        if d.phase == rune::Phase::Down {
            d.set_data_rect([0.; 4]);
            let Some(c) = self.begin(source, item, revision) else {
                return Outcome::Ignored;
            };
            d.set_data_rect(c.token.scratch());
        }
        let Some(token) = Token::read(d.data_rect()) else {
            return Outcome::Ignored;
        };
        let Some(c) = self
            .active
            .filter(|c| c.token == token && c.source == source)
        else {
            return Outcome::Ignored;
        };
        if d.cancelled() || c.item != item {
            return self.cancel(token);
        }
        let release = d.phase == rune::Phase::Up;
        match d.screen_point() {
            Some(screen) => self.desktop(source, token, revision, screen, release),
            None => self.local(source, token, revision, Some(d.window_point()), release),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair() -> (Transfer, Window, Window) {
        let mut t = Transfer::default();
        let main = t.open(0, "studio-main").unwrap();
        let peer = t.open(1, "float-mixer:7").unwrap();
        assert_eq!(
            t.update(
                main,
                Client::new((800., 600.), 1., Some(((0, 0), (800, 600))))
            ),
            Outcome::Ignored
        );
        assert_eq!(
            t.update(
                peer,
                Client::new((640., 480.), 1.875, Some(((-1600, -80), (1200, 900))))
            ),
            Outcome::Ignored
        );
        (t, main, peer)
    }

    #[test]
    fn destination_zoom_and_negative_desktop_origin_with_half_open_edges() {
        let (mut t, main, peer) = pair();
        let c = t.begin(main, 42, 6).unwrap();
        assert_eq!(
            t.desktop(main, c.token, 6, (-1450, 295), false),
            Outcome::Preview(
                c,
                Some(Local {
                    window: peer,
                    point: [80., 200.]
                })
            )
        );
        for outside in [(-1601, -80), (-400, 0), (-1600, 820), (i32::MAX, i32::MIN)] {
            assert_eq!(
                t.desktop(main, c.token, 6, outside, false),
                Outcome::Preview(c, None)
            );
        }
        assert_eq!(
            t.desktop(main, c.token, 6, (-1600, -80), true),
            Outcome::Release(
                c,
                Local {
                    window: peer,
                    point: [0., 0.]
                }
            )
        );
        assert_eq!(t.cancel(c.token), Outcome::Ignored);
        assert_eq!(
            t.desktop(main, c.token, 6, (10, 10), true),
            Outcome::Ignored
        );
    }

    #[test]
    fn movement_and_overlaps_never_reuse_the_last_preview() {
        let (mut t, main, peer) = pair();
        let c = t.begin(main, 9, 2).unwrap();
        assert!(matches!(
            t.desktop(main, c.token, 2, (-950, 40), false),
            Outcome::Preview(_, Some(_))
        ));
        let moved = Client::new((640., 480.), 1.25, Some(((10, 20), (800, 600))));
        assert_eq!(t.update(peer, moved), Outcome::Ignored);
        assert_eq!(
            t.desktop(main, c.token, 2, (-950, 40), true),
            Outcome::Restore(c)
        );
        let c = t.begin(main, 9, 2).unwrap();
        assert_eq!(
            t.desktop(main, c.token, 2, (20, 30), true),
            Outcome::Restore(c)
        );
    }

    #[test]
    fn stale_keys_tokens_and_close_cannot_affect_a_reopened_host() {
        let (mut t, main, old) = pair();
        let c = t.begin(main, 11, 5).unwrap();
        assert!(t.begin(old, 12, 5).is_none());
        assert!(matches!(
            t.desktop(main, c.token, 5, (-900, 100), false),
            Outcome::Preview(_, Some(_))
        ));
        assert_eq!(t.close(old), Outcome::Restore(c));
        let new = t.open(1, "float-mixer:8").unwrap();
        assert!(!t.matches(old, Some("float-mixer:8")));
        assert!(!t.matches(new, Some("float-mixer:7")));
        assert!(t.matches(new, Some("float-mixer:8")));
        assert_eq!(
            t.update(new, Client::new((320., 220.), 2., None)),
            Outcome::Ignored
        );
        let fresh = t.begin(new, 11, 5).unwrap();
        assert_eq!(t.close(old), Outcome::Ignored);
        assert_eq!(t.interrupt(old), Outcome::Ignored);
        assert_eq!(t.cancel(c.token), Outcome::Ignored);
        assert_eq!(
            t.desktop(old, fresh.token, 5, (90, 60), true),
            Outcome::Ignored
        );
        assert_eq!(
            t.local(old, fresh.token, 5, Some([1., 2.]), true),
            Outcome::Ignored
        );
        assert_eq!(t.interrupt(new), Outcome::Restore(fresh));
        assert_eq!(t.interrupt(new), Outcome::Ignored);
        let last = t.begin(new, 11, 5).unwrap();
        assert_eq!(t.close(new), Outcome::Restore(last));
    }

    #[test]
    fn target_routed_payload_needs_no_desktop_origin() {
        let (mut t, main, peer) = pair();
        assert_eq!(
            t.update(peer, Client::new((480., 300.), 2., None)),
            Outcome::Ignored
        );
        let c = t.begin(main, 12, 4).unwrap();
        assert_eq!(
            t.desktop(main, c.token, 4, (80, 90), false),
            Outcome::Preview(c, None)
        );
        let hit = Local {
            window: peer,
            point: [30., 42.],
        };
        assert_eq!(
            t.local(peer, c.token, 4, Some(hit.point), false),
            Outcome::Preview(c, Some(hit))
        );
        assert_eq!(t.local(main, c.token, 4, None, false), Outcome::Ignored);
        assert_eq!(
            t.local(peer, c.token, 4, Some(hit.point), true),
            Outcome::Release(c, hit)
        );
        let c = t.begin(main, 12, 4).unwrap();
        assert_eq!(
            t.local(peer, c.token, 5, Some(hit.point), true),
            Outcome::Restore(c)
        );
    }

    #[test]
    fn bounded_registration_and_invalid_geometry_fail_closed() {
        let (mut t, main, _) = pair();
        assert!(t.open(1, "other").is_none());
        assert!(t.open(2, "studio-main").is_none());
        assert!(t.open(2, &"x".repeat(129)).is_none());
        for i in 2..9 {
            t.open(i, &format!("peer-{i}")).unwrap();
        }
        assert!(t.open(9, "too-many").is_none());
        let c = t.begin(main, 2, 3).unwrap();
        let mixed_frames = Client::new((800., 600.), 1.5, Some(((0, 0), (800, 600))));
        assert!(mixed_frames.is_none());
        assert_eq!(t.update(main, mixed_frames), Outcome::Restore(c));
        assert!(t.begin(main, 2, 3).is_none());
        assert!(Client::new((800., 600.), f32::NAN, None).is_none());
    }

    #[test]
    fn drag_scratch_preserves_every_token_bit() {
        for token in [Token(1), Token(0x0123_4567_89ab_cdef), Token(u64::MAX)] {
            assert_eq!(Token::read(token.scratch()), Some(token));
        }
        assert_eq!(Token::read([0.; 4]), None);
        assert_eq!(Token::read([0., 0., 0., 0.5]), None);
    }
}
