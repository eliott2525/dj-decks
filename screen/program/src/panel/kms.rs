//! The panel through the kernel: two pages of plain memory. One is shown while the other is drawn, and the display turns
//! from one to the other between two of its pictures, so no half picture is ever seen.
#![allow(unsafe_code)]

use crate::{
    clock::{self, Nanos},
    drawing::{Pace, Timer},
    turned::Fit,
};
use deck_paint::Paint;
use drm::{
    Device,
    buffer::{Buffer, DrmFourcc},
    control::{Device as Control, Event, Mode, PageFlipFlags, connector, crtc, dumbbuffer::DumbBuffer, framebuffer},
};
use std::{
    fs::{File, OpenOptions},
    os::fd::{AsFd, AsRawFd, BorrowedFd},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};

struct Card(File);

impl AsFd for Card {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl Device for Card {}
impl Control for Card {}

struct Page {
    memory: DumbBuffer,
    frame: framebuffer::Handle,
}

/// A panel that shows a black page of ours.
pub struct Display {
    card: Card,
    name: String,
    connector: connector::Handle,
    crtc: crtc::Handle,
    mode: Mode,
    /// What it showed before.
    before: Option<crtc::Info>,
    pages: [Page; 2],
    /// The page that is shown.
    front: usize,
    /// The display was told to turn the page, and didn't yet.
    turning: bool,
    /// This display can't turn pages by itself.
    plain: bool,
}

impl Display {
    /// The first panel that is connected, on this graphics card or on any.
    pub fn open(only: Option<&Path>) -> Result<Display, String> {
        if let Some(path) = only {
            return Display::on(path).map_err(|err| format!("can't use the panel on {}: {err}", path.display()));
        }
        let mut cards: Vec<PathBuf> = std::fs::read_dir("/dev/dri")
            .map(|dir| dir.flatten().map(|entry| entry.path()).collect())
            .unwrap_or_default();
        cards.retain(|path| path.file_name().is_some_and(|name| name.to_string_lossy().starts_with("card")));
        cards.sort();
        let mut why = "there is no panel here: /dev/dri has no card".to_owned();
        for path in cards {
            match Display::on(&path) {
                Ok(display) => return Ok(display),
                Err(err) => why = format!("can't use the panel on {}: {err}", path.display()),
            }
        }
        Err(why)
    }

    fn on(path: &Path) -> Result<Display, String> {
        let said = |what: &'static str| move |err: std::io::Error| format!("{what}: {err}");
        let file = OpenOptions::new().read(true).write(true).open(path).map_err(said("it can't be opened"))?;
        let card = Card(file);
        let all = card.resource_handles().map_err(said("it has no displays"))?;
        let connected = all.connectors().iter().filter_map(|one| card.get_connector(*one, true).ok());
        let connector = connected
            .filter(|one| one.state() == connector::State::Connected)
            .find(|one| !one.modes().is_empty())
            .ok_or("no display is connected")?;
        // The first one is the one that the panel likes best.
        let mode = connector.modes()[0];
        let now = connector.current_encoder().and_then(|one| card.get_encoder(one).ok()).and_then(|one| one.crtc());
        let possible = || {
            let mut encoders = connector.encoders().iter().filter_map(|one| card.get_encoder(*one).ok());
            encoders.find_map(|one| all.filter_crtcs(one.possible_crtcs()).first().copied())
        };
        let crtc = now.or_else(possible).ok_or("nothing can drive the display")?;
        // The kernel gives this to one program at a time. The first one that opens the card has it already.
        if let Err(err) = card.acquire_master_lock() {
            return Err(format!("another program draws on it, or this one may not: {err}"));
        }
        let page = || -> Result<Page, String> {
            let (wide, high) = mode.size();
            let size = (u32::from(wide), u32::from(high));
            let memory = card.create_dumb_buffer(size, DrmFourcc::Xrgb8888, 32).map_err(said("no memory"))?;
            let frame = card.add_framebuffer(&memory, 24, 32).map_err(said("no page"))?;
            Ok(Page { memory, frame })
        };
        let pages = [page()?, page()?];
        let before = card.get_crtc(crtc).ok();
        let name = format!("{}-{}", connector.interface().as_str(), connector.interface_id());
        let connector = connector.handle();
        card.set_crtc(crtc, Some(pages[0].frame), (0, 0), &[connector], Some(mode)).map_err(said("it stays dark"))?;
        Ok(Display { card, name, connector, crtc, mode, before, pages, front: 0, turning: false, plain: false })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn size(&self) -> (usize, usize) {
        let (wide, high) = self.mode.size();
        (wide.into(), high.into())
    }

    /// Two halves for the drawing thread: one waits for the display, the other puts pictures on it.
    pub fn start(self, fit: Fit) -> (Pages, Present) {
        let shown = Arc::new(AtomicU64::new(0));
        let timer = Timer::new(f64::from(self.mode.vrefresh()));
        let display = Arc::new(Mutex::new(self));
        (Pages { display: display.clone(), timer, shown: shown.clone() }, Present { display, fit, again: true, shown })
    }

    fn draw(&mut self, paint: &Paint, fit: Fit, edge: u32) -> std::io::Result<()> {
        let back = 1 - self.front;
        let page = &mut self.pages[back];
        let row = page.memory.pitch() as usize / 4;
        let mut memory = self.card.map_dumb_buffer(&mut page.memory)?;
        // SAFETY: any four bytes are a valid number, and what isn't in line is left out.
        let (_, pixels, _) = unsafe { memory.align_to_mut::<u32>() };
        fit.copy(paint.pixels(), paint.size(), pixels, row, edge);
        drop(memory);
        let frame = self.pages[back].frame;
        if !self.plain {
            match self.card.page_flip(self.crtc, frame, PageFlipFlags::EVENT, None) {
                Ok(()) => self.turning = true,
                // The panel sleeps, or is being plugged in. The next picture tries again.
                Err(err) if err.raw_os_error() == Some(libc::EBUSY) => return Err(err),
                Err(_) => self.plain = true,
            }
        }
        if self.plain {
            self.card.set_crtc(self.crtc, Some(frame), (0, 0), &[self.connector], Some(self.mode))?;
        }
        self.front = back;
        Ok(())
    }

    /// Waits until the page has turned, at most 100 ms.
    fn turned(&mut self) {
        let mut poll = libc::pollfd { fd: self.card.0.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: `poll` lives as long as the call.
        let ready = unsafe { libc::poll(&mut poll, 1, 100) };
        if ready > 0
            && let Ok(mut events) = self.card.receive_events()
            && events.any(|event| matches!(event, Event::PageFlip(_)))
        {
            self.turning = false;
        }
    }
}

impl Drop for Display {
    fn drop(&mut self) {
        // What was there before comes back, and when nothing was, the panel goes dark.
        let before = self.before.take();
        let frame = before.as_ref().and_then(crtc::Info::framebuffer);
        let mode = before.as_ref().and_then(crtc::Info::mode);
        if frame.is_some() && mode.is_some() {
            let _ = self.card.set_crtc(self.crtc, frame, (0, 0), &[self.connector], mode);
        } else {
            let _ = self.card.set_crtc(self.crtc, None, (0, 0), &[], None);
        }
        for page in &self.pages {
            let _ = self.card.destroy_framebuffer(page.frame);
            let _ = self.card.destroy_dumb_buffer(page.memory);
        }
        let _ = self.card.release_master_lock();
    }
}

fn lock(display: &Mutex<Display>) -> MutexGuard<'_, Display> {
    display.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The pace of the display.
pub struct Pages {
    display: Arc<Mutex<Display>>,
    timer: Timer,
    pub shown: Arc<AtomicU64>,
}

impl Pace for Pages {
    fn next(&mut self) -> Nanos {
        let mut display = lock(&self.display);
        if display.turning {
            display.turned();
            return clock::now();
        }
        drop(display);
        // Nothing new was shown, so no page turns.
        self.timer.next()
    }
}

/// Puts pictures on the panel.
pub struct Present {
    display: Arc<Mutex<Display>>,
    fit: Fit,
    again: bool,
    shown: Arc<AtomicU64>,
}

impl Present {
    pub fn put(&mut self, paint: &Paint, changed: bool) {
        self.again |= changed;
        let mut display = lock(&self.display);
        if self.again && !display.turning && display.draw(paint, self.fit, 0).is_ok() {
            self.again = false;
            self.shown.fetch_add(1, Ordering::Relaxed);
        }
    }
}
