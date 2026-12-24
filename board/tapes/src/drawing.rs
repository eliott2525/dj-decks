//! The drawing of the pins. It takes every pin from the table that the program of the board uses.
use board_watch::pins::{PINS, Use};

const INK: &str = "#241a40";
const SOFT: &str = "#5d5478";
const STEP: i32 = 34;
const TOP: i32 = 168;

/// The legs that are no GP pin: what they are, and what to do with them.
const OTHER: [(u8, &str, &str); 14] = [
    (3, "GND", ""),
    (8, "GND", ""),
    (13, "GND", ""),
    (18, "GND", ""),
    (23, "GND", ""),
    (28, "GND", ""),
    (30, "RUN", "Connect nothing"),
    (33, "AGND", "Tempo slider, bottom end"),
    (35, "ADC_VREF", "Tempo slider, top end, and nothing else"),
    (36, "3V3 OUT", "All resistors to 3.3 V, and the wheel"),
    (37, "3V3_EN", "Connect nothing"),
    (38, "GND", ""),
    (39, "VSYS", "Connect nothing"),
    (40, "VBUS", "Connect nothing: 5 V"),
];

/// The colour of a group, by what the pin is for.
fn colour(is: Use) -> &'static str {
    match is {
        Use::Key(_) => "#cbc4ff",
        Use::BrowseA | Use::BrowseB => "#ffd98f",
        Use::Tempo(_) => "#a9e2a6",
        Use::Light(_) => "#ffb3a1",
        Use::SensorOut | Use::SensorSelect | Use::SensorClock | Use::SensorIn | Use::Hand | Use::HandPower => "#a9dcff",
        Use::Saw => "#ffffff",
        Use::Free => "#f1f0f4",
    }
}

pub fn pins() -> String {
    let mut out = String::from(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1200 930" font-family="system-ui, sans-serif" font-size="17">
<title>Which wire goes to which pin of the button board</title>
<rect width="1200" height="930" fill="#fff"/>
"##,
    );
    let mut text = |x: i32, y: i32, anchor: &str, colour: &str, more: &str, words: &str| {
        let words = words.replace('&', "&amp;").replace('<', "&lt;");
        out += &format!("<text x=\"{x}\" y=\"{y}\" text-anchor=\"{anchor}\" fill=\"{colour}\"{more}>{words}</text>\n");
    };
    text(40, 44, "start", INK, " font-size=\"26\" font-weight=\"700\"", "Raspberry Pi Pico 2 H, seen from above");
    text(
        40,
        72,
        "start",
        SOFT,
        "",
        "Provisional: nothing has been wired yet. Unplug the cable before you move a wire. 3.3 V only.",
    );
    let height = 19 * STEP + 56;
    let mut boxes = format!(
        "<rect x=\"400\" y=\"{}\" width=\"260\" height=\"{height}\" rx=\"12\" fill=\"#e9f3ea\" stroke=\"{INK}\" stroke-width=\"2\"/>\n\
         <rect x=\"490\" y=\"{}\" width=\"80\" height=\"34\" rx=\"4\" fill=\"#d8d8dc\" stroke=\"{INK}\" stroke-width=\"2\"/>\n",
        TOP - 28,
        TOP - 54,
    );
    text(530, TOP - 62, "middle", INK, " font-weight=\"600\"", "Micro-USB to the player");
    for leg in 1..=40u8 {
        let left = leg <= 20;
        let y = TOP + STEP * i32::from(if left { leg - 1 } else { 40 - leg });
        let (edge, inside, outside, anchor, inner) =
            if left { (400, 424, 372, "end", "start") } else { (660, 636, 688, "start", "end") };
        let (name, fill, to, part) = match PINS.iter().find(|p| p.leg == leg) {
            Some(pin) => (format!("GP{}", pin.gp), colour(pin.is), pin.to, pin.part),
            None => {
                let (_, name, to) = OTHER.iter().find(|o| o.0 == leg).expect("40 legs, all known");
                let nothing = to.starts_with("Connect nothing");
                (name.to_string(), if nothing { "#ffffff" } else { "#5d5478" }, *to, "")
            }
        };
        boxes += &format!(
            "<circle cx=\"{edge}\" cy=\"{y}\" r=\"9\" fill=\"{fill}\" stroke=\"{INK}\" stroke-width=\"2\"/>\n"
        );
        text(inside, y + 6, inner, INK, " font-weight=\"600\"", &format!("{leg}"));
        text(if left { 460 } else { 600 }, y + 6, inner, SOFT, "", &name);
        if part.is_empty() {
            text(outside, y + 6, anchor, if to.starts_with("Connect") { SOFT } else { INK }, "", to);
        } else {
            let (first, second) = if left { (part, to) } else { (to, part) };
            let bold = |yes: bool| if yes { " font-weight=\"600\"" } else { "" };
            let words = format!(
                "<tspan{} fill=\"{}\">{first}</tspan><tspan{} fill=\"{}\" dx=\"12\">{second}</tspan>",
                bold(!left),
                if left { SOFT } else { INK },
                bold(left),
                if left { INK } else { SOFT },
            );
            boxes += &format!("<text x=\"{outside}\" y=\"{}\" text-anchor=\"{anchor}\">{words}</text>\n", y + 6);
        }
    }
    let foot = TOP + height + 8;
    text(
        40,
        foot,
        "start",
        INK,
        "",
        "Every button joins its pin to ground (GND) while it is pressed. The resistor holds the pin at 3.3 V the rest of the time.",
    );
    text(
        40,
        foot + 26,
        "start",
        INK,
        "",
        "The middle contact of Browse goes to ground. Each track of the tempo slider has 100 nF to pin 33.",
    );
    // The board lies under the words.
    let start = out.find("<text").expect("there are words");
    out.insert_str(start, &boxes);
    out + "</svg>\n"
}
