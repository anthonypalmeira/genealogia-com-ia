use std::time::Duration;

use super::retry_after;

#[test]
fn retry_after_reads_the_three_formats_of_an_http_date() {
    // 30 s before the example of RFC 9110, Sun, 06 Nov 1994 08:49:37 GMT.
    let now_ms = 784_111_747_000;
    for date in [
        "Sun, 06 Nov 1994 08:49:37 GMT",
        "Sunday, 06-Nov-94 08:49:37 GMT",
        "Sun Nov  6 08:49:37 1994",
    ] {
        assert_eq!(
            retry_after(date, now_ms),
            Some(Duration::from_secs(30)),
            "{date}"
        );
    }
    // A date already past asks for no pause.
    assert_eq!(
        retry_after("Sun, 06 Nov 1994 08:49:00 GMT", now_ms),
        Some(Duration::ZERO)
    );
}
