//! The small drawings for the keys, on a grid of 24, from `icons.js` of the approved prototype.
use deck_paint::Icon;
use std::sync::LazyLock;

/// How wide the lines of an icon are, in its own 24 steps.
pub const STROKE: f32 = 1.7;

macro_rules! icons {
    ($($name:ident $path:literal)*) => {
        $(pub static $name: LazyLock<Icon> = LazyLock::new(|| Icon::new($path).expect("a path of our own"));)*

        #[test]
        fn every_icon_can_be_read() {
            $(LazyLock::force(&$name);)*
        }
    };
}

icons! {
    USB "M12 21v-9M8 12h8v9H8zM9.5 12V4h5v8M11 7.2h.1M13 7.2h.1"
    FOLDER "M3.5 6h6l2 2.5h9V19h-17z"
    BACK "M20 12H5M11 5.5 4.5 12l6.5 6.5"
    NOTE "M10 18V5l8 2.5M10 18a3 2.4 0 1 1-6 0 3 2.4 0 0 1 6 0"
    ARTIST "M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8M4.5 20c.6-3.6 3.6-5.5 7.5-5.5s6.9 1.9 7.5 5.5"
    BPM "M8.5 4h7L19 20H5zM12 15l4.5-8M6 15h12"
    KEY "M9 4v16M9 14.5c3-3 7-2 7 .8 0 2.4-3.5 3.7-7 4.7"
    PLAYLIST "M4 7h2M4 12h2M4 17h2M9.5 7H20M9.5 12H20M9.5 17H20"
    MATCHING "M9.5 17a5 5 0 1 0 0-10 5 5 0 0 0 0 10M14.5 17a5 5 0 1 0 0-10 5 5 0 0 0 0 10"
    HISTORY "M12 20.5a8.5 8.5 0 1 0-8.5-8.5M3.5 7v5h5M12 7.5V12l3 2"
    ADDED "M4 6.5h16V20H4zM4 10.5h16M8 4v4M16 4v4M12 13v4M10 15h4"
    INFO "M12 20.5a8.5 8.5 0 1 0 0-17 8.5 8.5 0 0 0 0 17M12 11v5.5M12 7.7v.1"
    LOOP "M8 7H16a4 4 0 0 1 4 4v1a4 4 0 0 1-4 4H8a4 4 0 0 1-4-4v-.5M11 3.5 7.5 7l3.5 3.5"
}
