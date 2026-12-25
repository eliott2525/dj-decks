//! The colours, from `screen.css` of the approved prototype. Nothing else has colours of its own.
use deck_paint::Colour;

pub const GROUND: Colour = Colour::hex(0x08090a);
pub const RAISED: Colour = Colour::hex(0x16181a);
pub const RAISED_2: Colour = Colour::hex(0x24282b);
pub const LINE: Colour = Colour::hex(0x3b4246);
pub const INK: Colour = Colour::hex(0xf4f3ef);
pub const QUIET: Colour = Colour::hex(0xa2abaf);
pub const FAINT: Colour = Colour::hex(0x59646a);
/// The waveform: low, middle and high notes.
pub const LOW: Colour = Colour::hex(0x1c5f9e);
pub const MID: Colour = Colour::hex(0x4fa3dc);
pub const HIGH: Colour = Colour::hex(0xe6f3fb);
/// The first beat of a bar, Quantize, Slip and MT.
pub const FIRST: Colour = Colour::hex(0xff4236);
pub const LOOP: Colour = Colour::hex(0xff9a2e);
pub const LOOP_INK: Colour = Colour::hex(0x1b0e00);
pub const CUE: Colour = Colour::hex(0xffc53d);
/// On a player, or a key that goes well with the master.
pub const GO: Colour = Colour::hex(0x41dc86);
/// The same in the chosen row, where [`GO`] can't be read on the blue.
pub const GO_ON_PICK: Colour = Colour::hex(0x9dffc9);
pub const MASTER: Colour = Colour::hex(0xff7f24);
pub const MASTER_INK: Colour = Colour::hex(0x1b0d00);
/// What was chosen.
pub const PICK: Colour = Colour::hex(0x2272d6);
/// The line of now.
pub const HEAD: Colour = Colour::hex(0xffffff);
/// The tile that says where the music comes from.
pub const SOURCE: Colour = Colour::hex(0x17355f);
/// Around the screen, in a window.
pub const ROOM: Colour = Colour::hex(0x101213);
/// The drawn controls around the screen.
pub const PANEL: Colour = Colour::hex(0x2b2f31);
pub const PANEL_2: Colour = Colour::hex(0x3a3f42);
pub const PANEL_LINE: Colour = Colour::hex(0x4b5256);
pub const PANEL_INK: Colour = Colour::hex(0xe9ebeb);
pub const PANEL_QUIET: Colour = Colour::hex(0xa5adb0);
pub const PANEL_DARK: Colour = Colour::hex(0x1d2021);
