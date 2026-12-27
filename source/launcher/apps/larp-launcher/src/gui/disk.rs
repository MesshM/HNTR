pub(super) fn readable(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        format!("{:.1} GB", bytes as f64 / 1e9)
    } else if bytes >= 1_000_000 {
        format!("{:.0} MB", bytes as f64 / 1e6)
    } else if bytes >= 1000 {
        format!("{:.0} KB", bytes as f64 / 1e3)
    } else {
        format!("{bytes} B")
    }
}

#[test]
fn sizes_read_in_the_largest_fitting_unit() {
    for (bytes, text) in [
        (15_400_000_000, "15.4 GB"),
        (820_000_000, "820 MB"),
        (37_000, "37 KB"),
        (110, "110 B"),
    ] {
        assert_eq!(readable(bytes), text);
    }
}
