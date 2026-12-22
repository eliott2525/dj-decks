use deck_core::{CHUNK, SILENCE, Track};

/// A Track clone shares the decoder's sound, even when the original
/// Arc is gone. The decoder must keep working for that reader.
#[test]
fn a_cloned_track_keeps_an_unfinished_decode_alive() {
    let (mut writer, track) = Track::new(96_000, None);
    let handle = (*track).clone();
    assert!(handle.same(&track));
    drop(track);
    assert!(writer.wanted());
    writer.push(&vec![[0.5, -0.5]; CHUNK]).unwrap();
    let mut out = [SILENCE; 2];
    assert_eq!(handle.read(CHUNK as i64 - 1, &mut out), 1);
    assert_eq!(out, [[0.5, -0.5], SILENCE]);
    drop(handle);
    assert!(!writer.wanted());
}
