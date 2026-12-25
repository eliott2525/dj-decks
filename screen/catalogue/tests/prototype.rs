//! The same questions to the approved prototype and to us. `prototype.txt` has its answers: `../../test/search.js` asked it.

use deck_catalogue::{By, Catalogue, Group, Key, Playlist, Song, SongId, What};

const TODAY: u32 = 20_811;

fn by(name: &str) -> Option<By> {
    [("title", By::Title), ("artist", By::Artist), ("bpm", By::Bpm), ("key", By::Key), ("added", By::Added)]
        .into_iter()
        .find_map(|(own, by)| (own == name).then_some(by))
}

fn ids(text: &str) -> Vec<SongId> {
    text.split_whitespace().map(|id| id.parse().unwrap()).collect()
}

#[test]
fn it_answers_as_the_prototype() {
    let lines: Vec<Vec<&str>> =
        include_str!("prototype.txt").lines().map(|line| line.split('\t').chain([""; 6]).collect()).collect();
    let of = |kind: &'static str| lines.iter().filter(move |line| line[0] == kind);
    let mut playlists: Vec<Playlist> = of("name")
        .filter(|line| line[1] == "playlist")
        .map(|line| Playlist { name: line[2].into(), songs: Vec::new() })
        .collect();
    let songs: Vec<Song> = (0..)
        .zip(of("song"))
        .map(|(id, line)| {
            for list in line[6].split(';').filter(|name| !name.is_empty()) {
                playlists.iter_mut().find(|own| own.name == list).unwrap().songs.push(id);
            }
            Song {
                title: line[1].into(),
                artist: line[2].into(),
                bpm: line[3].parse().ok(),
                key: Key::parse(line[4]),
                added: line[5].parse().ok(),
                ..Song::default()
            }
        })
        .collect();
    let all = Catalogue::new(songs, playlists);
    let mut asked = 0;
    for line in &lines {
        let here = line.join(" ");
        match line[0] {
            "find" => assert_eq!(all.list(What::Found(line[1]), by(line[2]), false), ids(line[3]), "{here}"),
            "next" => {
                let next = all.next(line[1]);
                assert_eq!(
                    (next.letters.iter().collect::<String>().as_str(), next.space),
                    (line[2], line[3] == "space")
                );
            }
            "all" => {
                let mut wanted = ids(line[2]);
                assert_eq!(all.list(What::All, by(line[1]), false), wanted, "{here}");
                wanted.reverse();
                assert_eq!(all.list(What::All, by(line[1]), true), wanted, "{here}");
            }
            "letters" => {
                let letters = (0..300).map(|id| all.letter(id, by(line[1]).unwrap(), TODAY)).collect::<Vec<_>>();
                assert_eq!(letters.join("|"), line[2]);
            }
            "matching" => {
                let playing: SongId = line[1].parse().unwrap();
                let what = What::Matching { key: all.song(playing).unwrap().key, bpm: line[2].parse().unwrap() };
                let mut found = all.list(what, None, false);
                // The prototype leaves out the track that plays. Here the screen does, because it knows which one it is.
                found.retain(|id| *id != playing);
                assert_eq!(found, ids(line[3]), "{here}");
            }
            "name" => {}
            "song" => continue,
            other => panic!("{other}"),
        }
        asked += 1;
    }
    for (kind, group) in
        [("artist", Group::Artist), ("bpm", Group::Bpm), ("key", Group::Key), ("playlist", Group::Playlist)]
    {
        let wanted: Vec<_> = of("name").filter(|line| line[1] == kind).collect();
        let names = all.names(group);
        assert_eq!(names.len(), wanted.len(), "{kind}");
        for (name, line) in wanted.iter().enumerate() {
            assert_eq!((names[name].words.as_str(), names[name].many), (line[2], ids(line[3]).len()));
            assert_eq!(all.list(What::Behind { group, name }, Some(By::Title), false), ids(line[3]), "{}", line[2]);
        }
    }
    assert!(asked > 300 && all.songs().len() == 300, "{asked}");
}
