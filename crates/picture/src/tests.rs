//! Small files written by hand. Whole ones and damaged ones come from `breener-suite damage`.

use super::*;

const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 1, 8, 6, 0, 0, 0, 244, 34, 127, 138, 0, 0, 0, 14, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 0, 66, 13, 0, 15, 122, 3, 126, 119, 233, 127, 151, 0,
    0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];
const GIF: &[u8] = &[71, 73, 70, 56, 57, 97, 2, 0, 1, 0, 128, 0, 0, 255, 0, 0, 0, 0, 255, 44, 0, 0, 0, 0, 2, 0, 1, 0, 0, 2, 2, 68, 10, 0, 59];
const RED: Pixel = [255, 0, 0, 255];

#[test]
fn small_pictures_have_their_pixels() {
    let p = decode(PNG, 100, (2, 1)).unwrap();
    assert_eq!((p.pixels, p.opaque), (vec![RED, [0, 0, 255, 128]], false));
    let p = decode(GIF, 100, (2, 1)).unwrap();
    assert_eq!((p.pixels, p.opaque), (vec![RED, [0, 0, 255, 255]], true));
}

#[test]
fn another_size_mixes_by_how_much_each_pixel_hides() {
    // Red counts twice as much as the blue that is half there.
    let p = decode(PNG, 100, (1, 1)).unwrap();
    assert_eq!(p.pixels.len(), 1);
    assert!(p.pixels[0][0] > 150 && p.pixels[0][2] < 105 && (185..=197).contains(&p.pixels[0][3]), "{:?}", p.pixels);
    assert_eq!(decode(GIF, 100, (6, 3)).unwrap().pixels.len(), 18);
}

#[test]
fn what_is_too_large_or_cut_off_is_an_error_or_a_part() {
    assert!(decode(PNG, 1, (2, 1)).is_err());
    for n in 0..PNG.len() {
        let _ = decode(&PNG[..n], 100, (2, 1));
    }
    for n in 0..GIF.len() {
        let _ = decode(&GIF[..n], 100, (2, 1));
    }
}

#[test]
fn an_svg_is_drawn_in_its_own_box() {
    let (doc, root) = svg::read(b"<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 2 1'><rect width='1' height='1' fill='red'/></svg>").unwrap();
    let p = svg::draw(&doc, root, (4, 2), &std::rc::Rc::new(breener_css::Style::initial(false)), None, None);
    assert_eq!(p.pixels[0..4], [RED, RED, [0; 4], [0; 4]]);
}
