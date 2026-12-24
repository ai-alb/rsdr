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
fn copies_follow_the_size_on_screen() {
    assert_eq!(step_for(10.0, 0), 256);
    assert_eq!(step_for(257.0, 0), 512);
    assert_eq!(step_for(9000.0, 0), 4096);
    // one step up is kept until the picture is clearly smaller
    assert_eq!(step_for(500.0, 1024), 1024);
    assert_eq!(step_for(380.0, 1024), 512);
    assert_eq!(step_for(100.0, 4096), 256);
    let small = Arc::new(Picture::new(png(40, 10)).unwrap());
    let mut copies: Copies<u32> = Copies::default();
    assert_eq!(copies.sides(&[(small.clone(), 3000.0)])[&small.id], 40);
}

#[test]
fn copies_on_screen_fit_the_atlas() {
    let mut copies: Copies<u32> = Copies::default();
    for n in [1, 2, 3, 9, 100, 600] {
        let shown: Vec<_> = (0..n).map(|i| (Arc::new(Picture { id: i + 1, bytes: Vec::new(), width: 6000, height: 6000, origin: None, vector: false }), 6000.0)).collect();
        let sides = copies.sides(&shown);
        let pixels: u64 = shown.iter().map(|(p, _)| area(p, sides[&p.id])).sum();
        assert!(pixels <= ATLAS_ROOM, "{n} pictures: {pixels}");
    }
}

#[test]
fn copies_off_screen_go_first_when_too_many_are_held() {
    let first = Arc::new(Picture::new(png(8, 8)).unwrap());
    let second = Arc::new(Picture::new(png(8, 9)).unwrap());
    let mut copies: Copies<u32> = Copies::default();
    for picture in [&first, &second] {
        copies.sides(&[]);
        copies.get(picture, 8);
        while !copies.poll(|p| p.width) {
            std::thread::yield_now();
        }
    }
    let shown = HashMap::from([(first.id, 8)]);
    copies.trim(&shown, usize::MAX);
    assert_eq!(copies.held.len(), 2);
    copies.trim(&shown, 0);
    assert!(copies.held.contains_key(&first.id) && !copies.held.contains_key(&second.id));
}

#[test]
fn a_name_is_made_safe_and_keeps_its_kind() {
    use super::origin::file_name;
    assert_eq!(file_name("Holiday photo.JPG", "JPG").as_deref(), Some("Holiday photo.JPG"));
    assert_eq!(file_name("..\\..\\a/b:c?.png", "PNG").as_deref(), Some("b_c_.png"));
    assert_eq!(file_name("run.hta", "PNG").as_deref(), Some("run.hta.png"));
    assert_eq!(file_name("con.png", "PNG").as_deref(), Some("_con.png"));
    assert_eq!(file_name(" . ", "PNG"), None);
    assert!(file_name(&"x".repeat(999), "GIF").is_some_and(|n| n.len() == 150));
}
