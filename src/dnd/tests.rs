use super::*;

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn record(name: &str, flags: u32, attributes: u32, size: u32) -> Vec<u8> {
    let mut r = vec![0; RECORD];
    r[..4].copy_from_slice(&flags.to_le_bytes());
    r[36..40].copy_from_slice(&attributes.to_le_bytes());
    r[68..72].copy_from_slice(&size.to_le_bytes());
    let name = utf16(name);
    r[NAME..NAME + name.len()].copy_from_slice(&name);
    r
}

fn group(count: u32, records: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = count.to_le_bytes().to_vec();
    records.iter().for_each(|r| bytes.extend_from_slice(r));
    bytes
}

#[test]
fn moving_is_never_chosen() {
    assert_eq!(effect(7), COPY);
    assert_eq!(effect(6), LINK);
    assert_eq!(effect(2), 0);
}

#[test]
fn text_stops_at_zero() {
    assert_eq!(wide(&utf16("a\u{e9}\0b")), "a\u{e9}");
    assert_eq!(wide(&[65, 0, 66]), "A");
    assert_eq!(wide(&[]), "");
}

#[test]
fn shortcuts_and_folders_are_left_out_and_indexes_kept() {
    let records = [record("x.URL", 0, 0, 0), record("folder", HAS_ATTRIBUTES, DIRECTORY, 0), record("p.jpg", HAS_SIZE, 0, 9)];
    assert_eq!(listed(&group(3, &records)), [Listed { index: 2, name: "p.jpg".into(), size: Some(9) }]);
}

#[test]
fn a_damaged_list_gives_only_what_is_whole() {
    let mut bytes = group(u32::MAX, &[record("a.png", 0, 0, 0)]);
    bytes.extend_from_slice(&[1; 100]);
    assert_eq!(listed(&bytes), [Listed { index: 0, name: "a.png".into(), size: None }]);
    assert!(listed(&[1, 0]).is_empty());
}
