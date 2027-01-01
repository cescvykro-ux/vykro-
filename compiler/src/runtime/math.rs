pub fn checked_add(left: i64, right: i64) -> Option<i64> {
    left.checked_add(right)
}

pub fn checked_subtract(left: i64, right: i64) -> Option<i64> {
    left.checked_sub(right)
}

pub fn checked_multiply(left: i64, right: i64) -> Option<i64> {
    left.checked_mul(right)
}

pub fn checked_divide(left: i64, right: i64) -> Option<i64> {
    left.checked_div(right)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_math_checks_overflow_and_zero_division() {
        assert_eq!(checked_add(i64::MAX, 1), None);
        assert_eq!(checked_subtract(i64::MIN, 1), None);
        assert_eq!(checked_multiply(i64::MAX, 2), None);
        assert_eq!(checked_divide(10, 0), None);
    }
}
