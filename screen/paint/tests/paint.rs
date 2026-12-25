//! What the painter promises to the rest of the screen.
use deck_paint::*;

const INK: Colour = Colour::hex(0xf4f3ef);
const GROUND: Colour = Colour::hex(0x08090a);

fn at(paint: &Paint, x: usize, y: usize) -> [u8; 4] {
    let (wide, _) = paint.size();
    let i = (y * wide + x) * 4;
    paint.pixels()[i..i + 4].try_into().unwrap()
}

#[test]
fn a_rectangle_has_sharp_edges_and_its_own_colour() {
    let mut p = Paint::new(100.0, 50.0, 1.5);
    p.begin();
    p.rect(area(0.0, 0.0, 100.0, 50.0), GROUND);
    p.rect(area(10.3, 10.3, 20.0, 20.0), INK);
    assert!(p.finish());
    assert_eq!(p.size(), (150, 75));
    assert_eq!(at(&p, 14, 30), [8, 9, 10, 255]);
    assert_eq!(at(&p, 15, 30), [0xf4, 0xf3, 0xef, 255]);
}

#[test]
fn the_same_picture_is_not_filled_in_twice() {
    let mut p = Paint::new(100.0, 50.0, 1.0);
    let mut draw = |x: f32| {
        p.begin();
        p.rect_smooth(area(x, 0.0, 10.0, 10.0), INK);
        p.text(0.0, 40.0, Style::new(20.0, INK), "12.5");
        p.finish()
    };
    assert!(draw(1.0));
    assert!(!draw(1.0));
    assert!(draw(1.1));
}

#[test]
fn words_that_are_too_wide_end_in_dots() {
    let mut p = Paint::new(WIDE, HIGH, 1.0);
    p.begin();
    let style = Style::new(28.0, INK);
    let box_ = p.words(area(0.0, 0.0, 200.0, 40.0), Align::Left, style, "A name that is far too long for this place");
    assert!(box_.w <= 200.0 && box_.w > 160.0, "{box_:?}");
    assert!(p.said()[0].text.ends_with('…'));
    assert!(p.said()[0].text.starts_with("A name"));
}

#[test]
fn a_paragraph_has_no_more_lines_than_allowed_and_loses_no_word_before_the_dots() {
    let mut p = Paint::new(WIDE, HIGH, 1.0);
    p.begin();
    let style = Style::new(28.0, INK).bold();
    let high = p.paragraph(
        area(0.0, 0.0, 300.0, 100.0),
        32.5,
        2,
        Align::Left,
        style,
        "One two three four five six seven eight nine ten eleven",
    );
    assert_eq!(high, 65.0);
    let all: Vec<_> = p.said().iter().map(|s| s.text.as_str()).collect();
    assert_eq!(all.len(), 2);
    assert!("One two three four five six seven eight nine ten eleven".starts_with(all[0]), "{all:?}");
    assert!(all[1].ends_with('…'), "{all:?}");
    assert_eq!(p.paragraph(area(0.0, 0.0, 300.0, 100.0), 32.5, 2, Align::Left, style, "Short"), 32.5);
}

#[test]
fn a_wide_line_break_or_an_empty_text_does_no_harm() {
    let mut p = Paint::new(WIDE, HIGH, 1.0);
    p.begin();
    let style = Style::new(28.0, INK);
    for text in
        ["", "\n", "a\nb\tc", "\u{202e}abc", "🎛️", "日本語のタイトル", "עברית and العربية", "e\u{301}\u{301}\u{301}"]
    {
        p.words(area(0.0, 0.0, 100.0, 40.0), Align::Right, style, text);
        p.paragraph(area(0.0, 0.0, 20.0, 40.0), 20.0, 3, Align::Middle, style, text);
        p.words(area(0.0, 0.0, 0.0, 40.0), Align::Left, style, text);
    }
    p.finish();
    assert!(p.said().iter().all(|s| !s.text.contains("\n") || s.text == "\n" || s.text == "a\nb\tc"));
}

#[test]
fn digits_all_have_the_same_width_so_a_running_clock_stands_still() {
    let mut p = Paint::new(WIDE, HIGH, 1.0);
    for bold in [false, true] {
        let style = Style { bold, ..Style::new(72.0, INK) };
        let one = p.width(style, "1");
        for digit in '0'..='9' {
            assert!((p.width(style, &digit.to_string()) - one).abs() < 0.01, "{digit}");
        }
    }
}

#[test]
fn a_sheet_drawn_back_is_the_same_as_drawing_it() {
    let draw = |p: &mut Paint, dx: f32, dy: f32| {
        p.shape([(dx, dy + 20.0), (dx + 15.5, dy), (dx + 40.0, dy + 20.0)], INK);
        p.rect(area(dx + 3.0, dy + 3.0, 5.0, 5.0), Colour::hex(0xff4236).cover(0.5));
    };
    let mut a = Paint::new(100.0, 50.0, 2.0);
    a.begin();
    a.rect(area(0.0, 0.0, 100.0, 50.0), GROUND);
    draw(&mut a, 10.0, 10.0);
    a.finish();
    let mut b = Paint::new(100.0, 50.0, 2.0);
    let sheet = b.sheet(60.0, 30.0, |p| draw(p, 0.0, 0.0));
    b.begin();
    b.rect(area(0.0, 0.0, 100.0, 50.0), GROUND);
    b.picture(&sheet, area(10.0, 10.0, 60.0, 30.0));
    b.finish();
    let most = a.pixels().iter().zip(b.pixels()).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
    assert!(most <= 2, "{most}");
}

#[test]
fn nothing_is_drawn_outside_a_clip() {
    let mut p = Paint::new(100.0, 50.0, 1.0);
    p.begin();
    p.rect(area(0.0, 0.0, 100.0, 50.0), GROUND);
    p.clip(area(10.0, 10.0, 10.0, 10.0), |p| p.rect(area(0.0, 0.0, 100.0, 50.0), INK));
    p.rect(area(50.0, 0.0, 1.0, 1.0), INK);
    p.finish();
    assert_eq!(at(&p, 9, 15), [8, 9, 10, 255]);
    assert_eq!(at(&p, 15, 15), [0xf4, 0xf3, 0xef, 255]);
    assert_eq!(at(&p, 50, 0), [0xf4, 0xf3, 0xef, 255]);
}

#[test]
fn moved_things_and_their_words_stand_further_on() {
    let mut p = Paint::new(100.0, 50.0, 1.0);
    p.begin();
    p.moved(10.0, 20.0, |p| {
        p.moved(1.0, 1.0, |p| p.rect(area(0.0, 0.0, 2.0, 2.0), INK));
        p.words(area(0.0, 0.0, 50.0, 20.0), Align::Left, Style::new(10.0, INK), "a");
    });
    p.finish();
    assert_eq!(at(&p, 11, 21), [0xf4, 0xf3, 0xef, 255]);
    assert_eq!(at(&p, 10, 20)[3], 0);
    assert_eq!((p.said()[0].at.x, p.said()[0].at.middle().1), (10.0, 30.0));
}

#[test]
fn a_waveform_is_the_same_as_two_shapes_and_stands_under_the_rest() {
    let line: Vec<(f32, f32)> = (0..400)
        .map(|i| (i as f32 * 0.73 - 3.0, (i * 7919 % 40) as f32 * if i % 3 == 0 { 1.3 } else { 0.4 }))
        .collect();
    for scale in [1.0, 1.7] {
        let mut a = Paint::new(200.0, 100.0, scale);
        a.begin();
        a.rect(area(0.0, 0.0, 200.0, 100.0), GROUND);
        let up = line.iter().map(|(x, h)| (*x, 50.0 - h.min(50.0)));
        let down = line.iter().rev().map(|(x, h)| (*x, 50.0 + h.min(50.0)));
        a.shape(up.chain(down), INK);
        a.rect(area(90.0, 0.0, 5.0, 100.0), GROUND);
        a.finish();
        let mut b = Paint::new(200.0, 100.0, scale);
        b.begin();
        b.rect(area(90.0, 0.0, 5.0, 100.0), GROUND);
        b.mirrored(area(0.0, 0.0, 200.0, 100.0), GROUND, |lines| lines.fill(line.iter().copied(), INK));
        b.finish();
        let differ = a.pixels().iter().zip(b.pixels()).map(|(a, b)| f64::from(a.abs_diff(*b)));
        let (most, sum) = differ.fold((0.0_f64, 0.0), |(most, sum), x| (most.max(x), sum + x));
        assert!(most <= 12.0 && sum / (a.pixels().len() as f64) < 0.6, "{most} {}", sum / a.pixels().len() as f64);
        assert_eq!(b.colour_at(10.0, 10.0), Some(GROUND));
    }
}

#[test]
fn a_waveform_of_any_numbers_does_no_harm_and_a_new_one_is_a_new_picture() {
    let mut p = Paint::new(100.0, 50.0, 1.0);
    let odd = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -5.0, 0.0, 1e30];
    for x in odd {
        for y in odd {
            p.begin();
            p.mirrored(area(-20.0, 10.0, 300.0, 500.0), GROUND, |lines| {
                lines.fill([(0.0, 5.0), (x, y), (50.0, 5.0)], INK);
                lines.fill([(x, y), (60.0, 9.0)], INK.cover(0.5));
                lines.fill([(x, x)], INK);
                lines.fill([], INK);
            });
            p.finish();
        }
    }
    let mut draw = |high: f32| {
        p.begin();
        p.mirrored(area(0.0, 0.0, 100.0, 50.0), GROUND, |lines| lines.fill([(0.0, 5.0), (100.0, high)], INK));
        p.finish()
    };
    assert!(draw(5.0) && !draw(5.0) && draw(5.1));
}
