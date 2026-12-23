use super::badge_value;

#[test]
fn a_count_is_passed_through() {
    assert_eq!(badge_value(0), 0);
    assert_eq!(badge_value(1), 1);
    assert_eq!(badge_value(15), 15);
    assert_eq!(badge_value(i32::MAX), i64::from(i32::MAX));
}

#[test]
fn a_negative_count_clears_the_badge_instead_of_drawing_it() {
    assert_eq!(badge_value(-1), 0);
    assert_eq!(badge_value(i32::MIN), 0);
}
