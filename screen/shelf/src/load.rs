//! Loads one song of the shelf: brings it to the deck, and then looks itself for what nobody has prepared (rules D5 to D9).

use crate::bring::{Brought, Coming, Later, Listener};
use crate::prepared::{self, Found, Known};
use crate::shared::{Shared, guarded, thread};
use crate::tags;
use crate::visit::{Item, Visit};
use crate::{Step, Ticket};
use deck_catalogue::{Cover, Square};
use deck_core::Track;
use deck_load::{Identity, Load};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

/// The two sizes of a cover, in pixels.
const SIDES: [usize; 2] = [640, 96];

pub struct Loading {
    shared: Arc<Shared>,
    ticket: Ticket,
    /// Something was put on the deck.
    open: AtomicBool,
    finished: AtomicBool,
}

pub fn cover(file: &Path) -> Option<Cover> {
    let mut squares = decks_cover::read(file, &SIDES)?.into_iter().map(|square| {
        let side = u16::try_from(square.side).ok()?;
        Some(Square { side, rgba: square.rgba.into() })
    });
    Some(Cover { big: squares.next()??, small: squares.next()?? })
}

impl Listener for Loading {
    fn wanted(&self) -> bool {
        self.shared.wanted(self.ticket)
    }

    fn is_followed(&self) -> bool {
        self.shared.is_followed(self.ticket)
    }

    fn tell(&self, step: Step) -> bool {
        let opens = matches!(step, Step::Open(_));
        let told = self.shared.step(self.ticket, step);
        self.open.fetch_or(opens && told, SeqCst);
        told
    }

    fn read(&self, _: Identity) {
        self.shared.was_read(self.ticket);
    }
}

impl Loading {
    pub fn start(shared: Arc<Shared>, ticket: Ticket, item: Item, visit: Arc<Visit>) -> Arc<Loading> {
        let load = Arc::new(Loading { shared, ticket, open: AtomicBool::new(false), finished: AtomicBool::new(false) });
        let own = load.clone();
        let runs = thread("deck-shelf-load", move || {
            if guarded(|| own.run(item, &visit)).is_none() {
                if own.open.load(SeqCst) {
                    own.tell(Step::End { whole: false });
                } else {
                    own.shared.refuse(own.ticket, "The file stopped the program that reads it.".into());
                }
            }
            own.finished.store(true, SeqCst);
        });
        if !runs {
            load.shared.refuse(ticket, "The computer has no room for more work.".into());
            load.finished.store(true, SeqCst);
        }
        load
    }

    /// It has nothing more to tell.
    pub fn over(&self) -> bool {
        self.finished.load(SeqCst) || !self.wanted()
    }

    fn run(&self, item: Item, visit: &Arc<Visit>) {
        // Somebody who runs through a list and pushes the knob each time gets here fifty times.
        if !self.wanted() {
            return;
        }
        let Item { id, file, song, known } = item;
        let file: Arc<Path> = file.into();
        let load = Load::start(&file, known.as_ref().map(Known::expected));
        let (wave, tags) = match known.clone() {
            Some(known) => {
                let (top, file) = (visit.top.clone(), file.clone());
                // With another length, it is another file, and this is the waveform of other sound.
                let wave = move || known.may_be(&file).then(|| prepared::wave(&top, &known)).flatten();
                (Later::new("deck-shelf-wave", wave), Later::never())
            }
            None => {
                let file = file.clone();
                (Later::never(), Later::new("deck-shelf-tags", move || tags::read(&file)))
            }
        };
        let kept = visit.kept(id);
        let art = match kept {
            Some(_) => Later::never(),
            None => {
                let visit = visit.clone();
                Later::new("deck-shelf-cover", move || {
                    let cover = guarded(|| cover(&file)).flatten();
                    visit.keep(id, cover.clone());
                    cover
                })
            }
        };
        let grid = known.as_ref().and_then(Known::grid);
        let coming = Coming { load, song, cover: kept.flatten(), grid, wave, tags, art, same: Later::never() };
        let Some(Brought { track, same, unsure, wave }) = coming.bring(self) else { return };

        // The stick went before all of it was read. Its length is right, so what the library says of it stays: its waveform
        // on the screen, and the lists (rules W18 and D7).
        let unsure = unsure && known.is_some();
        if !(wave && (same || unsure)) {
            let wave = decks_wave::draw(&track);
            if !unsure {
                visit.drew(id, &wave);
            }
            if !self.tell(Step::Wave(Arc::new(wave))) {
                return;
            }
        }
        // Nobody prepared this sound, or nobody has looked for its beats.
        if (!same || known.is_some_and(|known| known.nobody_looked()))
            && let Some(Found { bpm, beats, first }) = find(&track)
        {
            self.tell(Step::Beats { bpm, beats, first });
            if !unsure {
                visit.found(id, bpm);
            }
        }
    }
}

/// Looks for the beats. Also when the finder has a doubt, as with the songs of the Mac (rule D8). Without the model that
/// listens, nobody knows where the bars begin.
fn find(track: &Track) -> Option<Found> {
    let found = beat_finder::find(track)?;
    Found::new(found.bpm, found.first.max(0.0), false, track.rate(), track.decoded())
}
