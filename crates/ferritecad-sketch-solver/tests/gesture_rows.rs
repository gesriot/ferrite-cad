// SPDX-License-Identifier: MIT
#[cfg(planegcs_linked)]
#[test]
#[allow(
    unsafe_code,
    reason = "The test-only numerical check takes no arguments or pointers"
)]
fn preview_gradients_match_central_differences_on_random_drawings() {
    #[link(name = "gesture_rows_test", kind = "static")]
    unsafe extern "C" {
        fn check_gesture_rows() -> i32;
    }
    // SAFETY: this synchronous test function owns all data on its stack.
    assert_eq!(unsafe { check_gesture_rows() }, -1, "failed ABI kind");
}
