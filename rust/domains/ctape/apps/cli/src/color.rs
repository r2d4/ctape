pub(crate) fn is_light(bg: (u8, u8, u8)) -> bool {
    let (red, green, blue) = bg;
    let luminance =
        ((299 * u16::from(red)) + (587 * u16::from(green)) + (114 * u16::from(blue))) / 1000;
    luminance > 128
}
