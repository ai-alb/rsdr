use super::*;

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(width, height, image::Rgba([10, 20, 30, 128])).write_to(&mut bytes, ImageFormat::Png).unwrap();
    bytes.into_inner()
}

#[test]
fn a_picture_is_taken_in_and_decoded_no_larger_than_asked() {
    let picture = Picture::new(png(40, 10)).unwrap();
    assert_eq!((picture.width, picture.height), (40, 10));
    assert!(picture.id > 0 && picture.id < 1 << 53);
    assert_eq!(Picture::new(png(40, 10)).unwrap(), picture);
    let (w, h, rgba) = picture.pixels(20).unwrap();
    assert_eq!((w, h, rgba.len()), (20, 5, 20 * 5 * 4));
    assert_eq!(&rgba[..4], [10, 20, 30, 128]);
    assert_eq!(picture.pixels(2048).unwrap().0, 40);
    assert!(Picture::new(b"not a picture".to_vec()).is_err());
    assert!(Picture::new(png(40, 10)[..20].to_vec()).is_err());
}

#[test]
fn copies_arrive_from_another_thread() {
    let picture = Arc::new(Picture::new(png(8, 8)).unwrap());
    let mut copies: Copies<u32> = Copies::default();
    assert_eq!(copies.get(&picture, 4), None);
    while !copies.poll(|p| p.width) {
        std::thread::yield_now();
    }
    assert_eq!(copies.get(&picture, 4), Some(4));
}

#[test]
fn every_picture_of_a_drawing_fits_the_atlas() {
    for n in [1, 16, 17, 64, 65, 256, 257, 1024] {
        let side = side_for(n) as usize;
        assert!(n <= (8192 / side) * (8192 / side), "{n} pictures at {side}");
    }
}
