//! The questions and the answers as bytes. Each one has its length before it, in 4 bytes. All numbers have the small end
//! first. What isn't exactly right is refused as a whole.

use std::io::{self, ErrorKind, Read, Write};

/// Goes up with each change. Two players with different numbers don't share.
pub const VERSION: u32 = 1;
/// The most bytes in one answer. The loader asks for as many at once.
pub const PIECE: usize = 1 << 18;
/// The most files that a library can have. There are 4 of the Mac, and 3 for each player that has corrected something.
pub const MOST_FILES: usize = 1000;
/// No question is longer.
pub(crate) const LONGEST_ASK: usize = 256;
/// No answer is longer: a piece, or the names of all files.
pub(crate) const LONGEST_ANSWER: usize = PIECE + 1024;
/// The longest name of a stick, in bytes.
const LONGEST_NAME: usize = 200;

/// One library on one stick: the number of the stick, the number that goes up each time that a Mac writes it, and a
/// checksum of what it says. Without the checksum, a copy of a stick that was written again elsewhere could look the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Which {
    pub stick: u64,
    pub number: u64,
    pub sum: u64,
}

/// The stick that is in the host now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Here {
    pub which: Which,
    pub name: String,
    /// Another number as soon as any file of the library has changed, for example because the owner corrected a beat on
    /// the host.
    pub state: u64,
}

/// What a guest can read. It never says a place on the stick: the host looks that up in the library.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum What {
    /// A file of the library itself, by its name. See [`is_plain`].
    Library(String),
    /// The music of the song with this number.
    Music([u8; 16]),
    /// Its waveform.
    Wave([u8; 16]),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// Which stick is there? It is also how a guest hears that the line still works.
    Look {
        version: u32,
    },
    /// The names and lengths of the files of the library.
    Files(Which),
    Length(Which, What),
    /// At most [`PIECE`] bytes from this place on.
    Read {
        which: Which,
        what: What,
        place: u64,
        count: u32,
    },
    /// Whether the music of this song is the file that the Mac wrote. The host reads all of it for that, on its own time.
    Check(Which, [u8; 16]),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// `None`: no stick is in.
    Here(Option<Here>),
    Files(Vec<(String, u64)>),
    Length(u64),
    /// Fewer than were asked for only at the end of the file.
    Bytes(Vec<u8>),
    /// `None`: it is still being read. Ask again.
    Checked(Option<bool>),
    No(No),
}

/// Why the host doesn't give it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum No {
    /// That stick isn't in, or was written again.
    OtherStick,
    /// The host is still reading the library of a stick that has just come. Ask again in a moment.
    Reading,
    /// The library doesn't know it.
    Unknown,
    /// It is there, and can't be read.
    Unreadable(String),
    /// The question makes no sense to this host.
    Strange,
    /// The two players have different versions of this program.
    Version,
}

impl std::error::Error for No {}

impl std::fmt::Display for No {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            No::OtherStick => "that stick isn't in the other player any more",
            No::Reading => "the other player is still reading its stick",
            No::Unknown => "the stick in the other player doesn't have it",
            No::Unreadable(why) => return write!(f, "the other player can't read it: {why}"),
            No::Strange => "the other player doesn't understand the question",
            No::Version => "the two players have different versions of this program",
        })
    }
}

/// A name that a file of the library can have, such as `LIBRARY.1` or `0000002A.C1`: large letters and digits, with one
/// point, at most 8 before it and 3 after it. It can't lead to another folder, so both sides look at it.
pub fn is_plain(name: &str) -> bool {
    let fits = |part: &str, most: usize| {
        (1..=most).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
    };
    name.split_once('.').is_some_and(|(stem, ending)| fits(stem, 8) && fits(ending, 3))
}

/// The longest beginning with at most `most` bytes that is still text.
fn cut(text: &str, most: usize) -> &str {
    let mut end = text.len().min(most);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

#[derive(Default)]
struct To(Vec<u8>);

impl To {
    fn byte(mut self, x: u8) -> To {
        self.0.push(x);
        self
    }

    fn u32(mut self, x: u32) -> To {
        self.0.extend(x.to_le_bytes());
        self
    }

    fn u64(mut self, x: u64) -> To {
        self.0.extend(x.to_le_bytes());
        self
    }

    fn text(mut self, text: &str) -> To {
        let text = cut(text, LONGEST_NAME);
        self.0.push(text.len() as u8);
        self.0.extend(text.as_bytes());
        self
    }

    fn which(self, which: Which) -> To {
        self.u64(which.stick).u64(which.number).u64(which.sum)
    }

    fn id(mut self, id: &[u8; 16]) -> To {
        self.0.extend(id);
        self
    }

    fn what(self, what: &What) -> To {
        match what {
            What::Library(name) => self.byte(0).text(name),
            What::Music(id) => self.byte(1).id(id),
            What::Wave(id) => self.byte(2).id(id),
        }
    }
}

struct From<'a>(&'a [u8]);

impl<'a> From<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }

    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }

    fn byte(&mut self) -> Option<u8> {
        self.array::<1>().map(|[x]| x)
    }

    fn u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Option<u64> {
        self.array().map(u64::from_le_bytes)
    }

    fn text(&mut self) -> Option<String> {
        let length = self.byte()?;
        String::from_utf8(self.take(length.into())?.to_vec()).ok()
    }

    fn which(&mut self) -> Option<Which> {
        Some(Which { stick: self.u64()?, number: self.u64()?, sum: self.u64()? })
    }

    fn what(&mut self) -> Option<What> {
        Some(match self.byte()? {
            0 => What::Library(self.text().filter(|name| is_plain(name))?),
            1 => What::Music(self.array()?),
            2 => What::Wave(self.array()?),
            _ => return None,
        })
    }

    /// `None` when something is left over.
    fn end<T>(self, value: T) -> Option<T> {
        self.0.is_empty().then_some(value)
    }
}

impl Ask {
    pub fn to_bytes(&self) -> Vec<u8> {
        let to = To::default();
        match self {
            Ask::Look { version } => to.byte(0).u32(*version),
            Ask::Files(which) => to.byte(1).which(*which),
            Ask::Length(which, what) => to.byte(2).which(*which).what(what),
            Ask::Read { which, what, place, count } => to.byte(3).which(*which).what(what).u64(*place).u32(*count),
            Ask::Check(which, id) => to.byte(4).which(*which).id(id),
        }
        .0
    }

    /// `None` when it isn't exactly one question.
    pub fn from_bytes(bytes: &[u8]) -> Option<Ask> {
        let mut from = From(bytes);
        let ask = match from.byte()? {
            0 => Ask::Look { version: from.u32()? },
            1 => Ask::Files(from.which()?),
            2 => Ask::Length(from.which()?, from.what()?),
            3 => {
                let (which, what, place, count) = (from.which()?, from.what()?, from.u64()?, from.u32()?);
                Ask::Read { which, what, place, count }
            }
            4 => Ask::Check(from.which()?, from.array()?),
            _ => return None,
        };
        from.end(ask)
    }
}

impl Answer {
    pub fn to_bytes(&self) -> Vec<u8> {
        let to = To::default();
        match self {
            Answer::Here(None) => to.byte(0),
            Answer::Here(Some(here)) => to.byte(1).which(here.which).text(&here.name).u64(here.state),
            Answer::Files(files) => {
                files.iter().fold(to.byte(2).u32(files.len() as u32), |to, (name, length)| to.text(name).u64(*length))
            }
            Answer::Length(length) => to.byte(3).u64(*length),
            Answer::Bytes(bytes) => {
                let mut to = To(Vec::with_capacity(bytes.len() + 1)).byte(4);
                to.0.extend(bytes);
                to
            }
            Answer::Checked(same) => to.byte(5).byte(same.map_or(2, u8::from)),
            Answer::No(No::OtherStick) => to.byte(6),
            Answer::No(No::Unknown) => to.byte(7),
            Answer::No(No::Unreadable(why)) => to.byte(8).text(why),
            Answer::No(No::Strange) => to.byte(9),
            Answer::No(No::Version) => to.byte(10),
            Answer::No(No::Reading) => to.byte(11),
        }
        .0
    }

    /// `None` when it isn't exactly one answer.
    pub fn from_bytes(bytes: &[u8]) -> Option<Answer> {
        let mut from = From(bytes);
        let answer = match from.byte()? {
            0 => Answer::Here(None),
            1 => Answer::Here(Some(Here { which: from.which()?, name: from.text()?, state: from.u64()? })),
            2 => {
                let count = from.u32()? as usize;
                if count > MOST_FILES {
                    return None;
                }
                let mut one = || Some((from.text().filter(|name| is_plain(name))?, from.u64()?));
                Answer::Files((0..count).map(|_| one()).collect::<Option<_>>()?)
            }
            3 => Answer::Length(from.u64()?),
            4 => Answer::Bytes(std::mem::take(&mut from.0).to_vec()),
            5 => Answer::Checked(match from.byte()? {
                0 => Some(false),
                1 => Some(true),
                2 => None,
                _ => return None,
            }),
            6 => Answer::No(No::OtherStick),
            7 => Answer::No(No::Unknown),
            8 => Answer::No(No::Unreadable(from.text()?)),
            9 => Answer::No(No::Strange),
            10 => Answer::No(No::Version),
            11 => Answer::No(No::Reading),
            _ => return None,
        };
        from.end(answer)
    }
}

/// Puts one message on the line, with its length before it.
pub(crate) fn send(to: &mut impl Write, message: &[u8]) -> io::Result<()> {
    let length = u32::try_from(message.len()).map_err(io::Error::other)?;
    let mut all = Vec::with_capacity(message.len() + 4);
    all.extend(length.to_le_bytes());
    all.extend(message);
    to.write_all(&all)
}

/// The next message, of at most `most` bytes. `read` fills all of what it gets, or gives an error.
pub(crate) fn receive(most: usize, mut read: impl FnMut(&mut [u8]) -> io::Result<()>) -> io::Result<Vec<u8>> {
    let mut length = [0; 4];
    read(&mut length)?;
    let length = u32::from_le_bytes(length) as usize;
    if length > most {
        return Err(io::Error::new(ErrorKind::InvalidData, "the message is too long"));
    }
    let mut message = vec![0; length];
    read(&mut message)?;
    Ok(message)
}

/// For the host, which has all the time in the world.
pub(crate) fn receive_whole(from: &mut impl Read, most: usize) -> io::Result<Vec<u8>> {
    receive(most, |to| from.read_exact(to))
}
