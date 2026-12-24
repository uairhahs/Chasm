//! Seam: mirror. A frame, a second screen's size and the area that changed
//! in; what to draw there out.

use chasm_core::menu::Rect;
use chasm_core::mirror::Fit;
use chasm_core::render::Image;

fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rect { x, y, w, h }
}

/// A frame in which every pixel differs from its neighbours.
fn frame(w: u32, h: u32, seed: u32) -> Image {
    let mut image = Image::solid(w, h, [0, 0, 0, 255]);
    for y in 0..h {
        for x in 0..w {
            let v = (x * 31 + y * 17 + seed) % 251;
            let c = u8::try_from(v).unwrap();
            image.set_pixel(x, y, [c, 255 - c, c / 2, 255]);
        }
    }
    image
}

fn draw(screen: &mut Image, (x, y, part): (u32, u32, Image)) {
    for py in 0..part.height() {
        for px in 0..part.width() {
            assert!(x + px < screen.width() && y + py < screen.height());
            screen.set_pixel(x + px, y + py, part.pixel(px, py));
        }
    }
}

fn all(image: &Image) -> Rect {
    rect(
        0,
        0,
        i32::try_from(image.width()).unwrap(),
        i32::try_from(image.height()).unwrap(),
    )
}

#[test]
fn a_frame_that_fits_is_copied_pixel_for_pixel_in_the_middle() {
    let frame = frame(32, 20, 0);
    let fit = Fit::new((32, 20), (38, 22)).unwrap();
    let (x, y, part) = fit.part(&frame, rect(4, 5, 6, 7)).unwrap();
    assert_eq!((x, y), (3 + 4, 1 + 5));
    assert_eq!((part.width(), part.height()), (6, 7));
    assert_eq!(part.pixel(0, 0), frame.pixel(4, 5));
    assert_eq!(part.pixel(5, 6), frame.pixel(9, 11));
}

#[test]
fn on_a_screen_twice_as_big_every_pixel_becomes_four() {
    let frame = frame(10, 6, 0);
    let fit = Fit::new((10, 6), (24, 13)).unwrap();
    let (x, y, part) = fit.part(&frame, rect(1, 2, 2, 1)).unwrap();
    assert_eq!((x, y), (2 + 2, 4));
    assert_eq!((part.width(), part.height()), (4, 2));
    for (px, py) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
        assert_eq!(part.pixel(px, py), frame.pixel(1, 2));
        assert_eq!(part.pixel(px + 2, py), frame.pixel(2, 2));
    }
}

#[test]
fn a_frame_that_is_too_big_is_shrunk_to_fit() {
    let frame = frame(64, 40, 0);
    let fit = Fit::new((64, 40), (32, 32)).unwrap();
    let (x, y, part) = fit.part(&frame, all(&frame)).unwrap();
    assert_eq!((x, y, part.width(), part.height()), (0, 6, 32, 20));
    assert_eq!(part.pixels(), frame.scaled(32, 20).pixels());
}

/// The point of it all: drawing what changed leaves the screen as if the
/// whole new frame had been drawn.
#[test]
fn drawing_the_changed_areas_equals_drawing_everything() {
    let before = frame(60, 40, 0);
    for screen in [(60, 40), (75, 47), (130, 90), (59, 40), (41, 33), (17, 90)] {
        let fit = Fit::new((60, 40), screen).unwrap();
        for area in [
            rect(0, 0, 60, 40),
            rect(0, 0, 1, 1),
            rect(59, 39, 1, 1),
            rect(13, 7, 11, 5),
            rect(30, 0, 7, 40),
            rect(-5, 35, 20, 20),
        ] {
            let mut after = before.clone();
            let changed = frame(60, 40, 90);
            for y in area.y.max(0)..(area.y + area.h).min(40) {
                for x in area.x.max(0)..(area.x + area.w).min(60) {
                    let (x, y) = (u32::try_from(x).unwrap(), u32::try_from(y).unwrap());
                    after.set_pixel(x, y, changed.pixel(x, y));
                }
            }
            let blank = Image::solid(screen.0, screen.1, [0, 0, 0, 255]);
            let mut whole = blank.clone();
            draw(&mut whole, fit.part(&after, all(&after)).unwrap());
            let mut parts = blank;
            draw(&mut parts, fit.part(&before, all(&before)).unwrap());
            draw(&mut parts, fit.part(&after, area).unwrap());
            assert!(whole.pixels() == parts.pixels(), "{screen:?} {area:?}");
        }
    }
}

#[test]
fn nothing_is_drawn_for_an_area_outside_or_a_screen_without_pixels() {
    let frame = frame(10, 10, 0);
    let fit = Fit::new((10, 10), (20, 20)).unwrap();
    assert!(fit.part(&frame, rect(10, 0, 5, 5)).is_none());
    assert!(fit.part(&frame, rect(2, 2, 0, 5)).is_none());
    assert!(Fit::new((10, 10), (0, 20)).is_none());
    assert!(Fit::new((0, 10), (20, 20)).is_none());
}
