use num_bigint::{BigInt, Sign};
use rust_decimal::Decimal;
use thiserror::Error;

const MAX_DECIMAL_SCALE: u32 = 28;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ExactDecimalError {
    #[error("exact Decimal result is not exactly representable without rescaling")]
    NotExactlyRepresentable,
}

/// Adds two Decimals using integer arithmetic and returns only an exactly representable result.
pub fn add(left: Decimal, right: Decimal) -> Result<Decimal, ExactDecimalError> {
    exact_sum([left, right])
}

/// Subtracts two Decimals using integer arithmetic and returns only an exactly representable result.
pub fn sub(left: Decimal, right: Decimal) -> Result<Decimal, ExactDecimalError> {
    exact_sum([left, -right])
}

/// Sums a complete sequence at its maximum input scale and converts only the final exact result.
pub fn exact_sum<I>(values: I) -> Result<Decimal, ExactDecimalError>
where
    I: IntoIterator<Item = Decimal>,
{
    let values = values.into_iter().collect::<Vec<_>>();
    let scale = values.iter().map(Decimal::scale).max().unwrap_or(0);
    let mantissa = values.into_iter().fold(BigInt::from(0u8), |sum, value| {
        sum + BigInt::from(value.mantissa()) * power_of_ten(scale - value.scale())
    });
    decimal_from_parts(mantissa, scale)
}

/// Multiplies two Decimals using integer arithmetic and returns only an exactly representable result.
pub fn mul(left: Decimal, right: Decimal) -> Result<Decimal, ExactDecimalError> {
    let mantissa = BigInt::from(left.mantissa()) * BigInt::from(right.mantissa());
    decimal_from_parts(mantissa, left.scale() + right.scale())
}

fn decimal_from_parts(mut mantissa: BigInt, mut scale: u32) -> Result<Decimal, ExactDecimalError> {
    if mantissa.sign() == Sign::NoSign {
        return Ok(Decimal::ZERO);
    }

    let ten = BigInt::from(10u8);
    while scale > 0 && &mantissa % &ten == BigInt::from(0u8) {
        mantissa /= &ten;
        scale -= 1;
    }

    let magnitude = if mantissa.sign() == Sign::Minus {
        -&mantissa
    } else {
        mantissa.clone()
    };
    if scale > MAX_DECIMAL_SCALE || magnitude > BigInt::from(Decimal::MAX.mantissa()) {
        return Err(ExactDecimalError::NotExactlyRepresentable);
    }

    let mantissa: i128 = mantissa
        .try_into()
        .map_err(|_| ExactDecimalError::NotExactlyRepresentable)?;
    Ok(Decimal::from_i128_with_scale(mantissa, scale))
}

fn power_of_ten(exponent: u32) -> BigInt {
    BigInt::from(10u8).pow(exponent)
}

#[cfg(test)]
mod tests {
    use super::{ExactDecimalError, add, exact_sum, mul, sub};
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;

    #[test]
    fn exact_add_and_sub_align_scales_without_rounding() {
        assert_eq!(add(dec!(0.1), dec!(0.2)), Ok(dec!(0.3)));
        assert_eq!(sub(dec!(0.3), dec!(0.1)), Ok(dec!(0.2)));
        assert_eq!(add(Decimal::MAX, Decimal::ZERO), Ok(Decimal::MAX));
        assert_eq!(sub(Decimal::MIN, Decimal::ZERO), Ok(Decimal::MIN));
        assert_eq!(
            add(Decimal::new(1, 28), Decimal::new(9, 28)),
            Ok(Decimal::new(1, 27))
        );
        assert_eq!(add(dec!(1.0), dec!(2.00)), Ok(dec!(3)));
    }

    #[test]
    fn exact_sum_defers_conversion_until_all_rows_are_accumulated() {
        let x = dec!(7922816251426433759354395033.4);
        let expected = dec!(7922816251426433759354395033.5);
        for amounts in [[x, dec!(0.05), dec!(0.05)], [dec!(0.05), dec!(0.05), x]] {
            assert_eq!(exact_sum(amounts), Ok(expected));
        }
        assert_eq!(exact_sum([]), Ok(Decimal::ZERO));
    }

    #[test]
    fn exact_arithmetic_rejects_results_that_need_rescaling() {
        for result in [
            mul(Decimal::MAX, dec!(0.25)),
            mul(Decimal::new(1, 28), dec!(0.30)),
            add(Decimal::MAX, Decimal::ONE),
            sub(Decimal::MIN, Decimal::ONE),
            add(Decimal::from(10), Decimal::new(1, 28)),
        ] {
            assert_eq!(result, Err(ExactDecimalError::NotExactlyRepresentable));
        }
    }

    #[test]
    fn exact_multiplication_removes_factors_of_ten_before_range_checks() {
        assert_eq!(mul(Decimal::MAX, dec!(1.0)), Ok(Decimal::MAX));
        assert_eq!(mul(dec!(12.50), dec!(0.20)), Ok(dec!(2.5)));
        assert_eq!(mul(Decimal::new(1, 28), dec!(1.0)), Ok(Decimal::new(1, 28)));
        assert_eq!(mul(Decimal::ZERO, Decimal::MAX), Ok(Decimal::ZERO));
    }
}
