//! Where the songs come from, as the show sees it: the shelf, or a stand-in for the bench and for tests.
use crate::{clock, made_up::MadeUp, options::Options};
use deck_catalogue::SongId;
use deck_shelf::{Place, Shelf, Ticket, Told};

/// The same calls as [`Shelf`]. None of them waits.
pub trait Music: Send {
    fn told(&mut self) -> Vec<Told>;
    fn cover(&self, song: SongId);
    fn small(&self, song: SongId);
    fn load(&mut self, song: SongId) -> Ticket;
    fn open(&mut self, place: Option<Place>);
    fn quiet(&self) -> bool;
}

/// The music that the command line asks for, or else what is at `usual`. It is called on the thread that draws.
pub fn from(options: &Options, usual: impl FnOnce() -> Option<Place>) -> MakesMusic {
    let songs = options.songs.map(|many| (many, options.today.unwrap_or_else(clock::today)));
    let place = if songs.is_some() { None } else { options.place.clone().or_else(usual) };
    Box::new(move || match songs {
        Some((many, today)) => Box::new(MadeUp::new(many, today)),
        None => Box::new(Shelf::new(place, || {})),
    })
}

/// Makes the music on the thread that will use it.
pub type MakesMusic = Box<dyn FnOnce() -> Box<dyn Music> + Send>;

impl Music for Shelf {
    fn told(&mut self) -> Vec<Told> {
        Shelf::told(self)
    }

    fn cover(&self, song: SongId) {
        Shelf::cover(self, song);
    }

    fn small(&self, song: SongId) {
        Shelf::small(self, song);
    }

    fn load(&mut self, song: SongId) -> Ticket {
        Shelf::load(self, song)
    }

    fn open(&mut self, place: Option<Place>) {
        Shelf::open(self, place);
    }

    fn quiet(&self) -> bool {
        Shelf::quiet(self)
    }
}
