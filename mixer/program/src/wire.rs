//! What a player sends. `engine/play/src/plug.rs` writes it, and this reads it.
//!
//! A connection begins with 16 bytes: `DECKS 1` and a line end, the rate, and the longest piece. Then come the pieces, one
//! after the other. Each one has the number of its first frame, how many frames it has, and then left and right of each
//! frame. The number counts since the player started, so a piece that is missing can be seen. The rate and the longest piece
//! are whole numbers of 32 bits, the number and the count have 64, and the sound is made of floats of 32 bits. The smallest
//! byte comes first.
//!
//! Nothing goes back to the player.

use mixer_core::Frame;
use std::io::{Error, ErrorKind, Read, Result};

const HELLO: &[u8; 8] = b"DECKS 1\n";
/// The longest piece that a player may send.
const MOST: usize = 8192;

/// The first words of a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hello {
    pub rate: u32,
    /// The longest piece that will come.
    pub longest: usize,
}

fn wrong(what: impl Into<String>) -> Error {
    Error::new(ErrorKind::InvalidData, what.into())
}

/// The next bytes, as many as fit. It waits for them.
fn next<const N: usize>(from: &mut impl Read) -> Result<[u8; N]> {
    let mut bytes = [0; N];
    from.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// Waits for the first words.
pub fn hello(from: &mut impl Read) -> Result<Hello> {
    if next(from)? != *HELLO {
        return Err(wrong("it doesn't speak as a player does"));
    }
    let rate = u32::from_le_bytes(next(from)?);
    let longest = u32::from_le_bytes(next(from)?) as usize;
    if !(1..=MOST).contains(&longest) {
        return Err(wrong(format!("its pieces would have {longest} frames, and {MOST} are the most")));
    }
    Ok(Hello { rate, longest })
}

/// Waits for the next piece, and puts it into `sound`. Gives the number of its first frame. `bytes` is only room.
pub fn piece(from: &mut impl Read, longest: usize, bytes: &mut Vec<u8>, sound: &mut Vec<Frame>) -> Result<u64> {
    let number = u64::from_le_bytes(next(from)?);
    let count = u64::from_le_bytes(next(from)?);
    // Before any room is made for it.
    let count = usize::try_from(count).ok().filter(|count| (1..=longest).contains(count));
    let count = count.ok_or_else(|| wrong(format!("a piece isn't between 1 and {longest} frames long")))?;
    bytes.resize(count * size_of::<Frame>(), 0);
    from.read_exact(bytes)?;
    sound.clear();
    sound.extend(
        bytes
            .as_chunks::<8>()
            .0
            .iter()
            .map(|&[a, b, c, d, e, f, g, h]| [f32::from_le_bytes([a, b, c, d]), f32::from_le_bytes([e, f, g, h])]),
    );
    Ok(number)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(rate: u32, longest: u32) -> Vec<u8> {
        [HELLO.as_slice(), &rate.to_le_bytes(), &longest.to_le_bytes()].concat()
    }

    fn sent(number: u64, count: u64, sound: &[f32]) -> Vec<u8> {
        let mut bytes = [number.to_le_bytes(), count.to_le_bytes()].concat();
        bytes.extend(sound.iter().flat_map(|x| x.to_le_bytes()));
        bytes
    }

    #[test]
    fn a_connection_is_read_as_it_was_sent() {
        let bytes = [first(48_000, 2), sent(7, 2, &[0.5, -0.25, 1.0, 0.0]), sent(9, 1, &[0.125, 2.0])].concat();
        let mut from = bytes.as_slice();
        assert_eq!(hello(&mut from).unwrap(), Hello { rate: 48_000, longest: 2 });
        let (mut room, mut sound) = (Vec::new(), Vec::new());
        assert_eq!(piece(&mut from, 2, &mut room, &mut sound).unwrap(), 7);
        assert_eq!(sound, [[0.5, -0.25], [1.0, 0.0]]);
        assert_eq!(piece(&mut from, 2, &mut room, &mut sound).unwrap(), 9);
        assert_eq!(sound, [[0.125, 2.0]]);
        // The player ended between two pieces.
        assert_eq!(piece(&mut from, 2, &mut room, &mut sound).unwrap_err().kind(), ErrorKind::UnexpectedEof);
    }

    #[test]
    fn a_piece_that_was_cut_is_no_piece() {
        let whole = sent(0, 2, &[0.5; 4]);
        for length in 0..whole.len() {
            let read = piece(&mut &whole[..length], 2, &mut Vec::new(), &mut Vec::new());
            assert_eq!(read.unwrap_err().kind(), ErrorKind::UnexpectedEof, "{length}");
        }
    }

    #[test]
    fn nonsense_is_refused_before_any_room_is_made() {
        for bytes in [b"GET / HTTP/1.1\r\n\r\n".to_vec(), first(48_000, 0), first(48_000, 8193)] {
            assert_eq!(hello(&mut bytes.as_slice()).unwrap_err().kind(), ErrorKind::InvalidData);
        }
        for count in [0, 3, u64::MAX] {
            let mut room = Vec::new();
            let read = piece(&mut sent(0, count, &[0.0; 6]).as_slice(), 2, &mut room, &mut Vec::new());
            assert_eq!((read.unwrap_err().kind(), room.capacity()), (ErrorKind::InvalidData, 0));
        }
    }
}
