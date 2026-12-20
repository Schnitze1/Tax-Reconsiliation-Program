use crate::exact_arithmetic;
use crate::scope::Currency;
use rust_decimal::{Decimal, RoundingStrategy};
use std::str::FromStr;
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceUnit {
    Dollars,
    WholeThousands,
}

impl FromStr for SourceUnit {
    type Err = MoneyError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value.trim().is_empty() {
            return Err(MoneyError::MissingUnit);
        }

        match value.trim().to_ascii_lowercase().as_str() {
            "dollar" | "dollars" => Ok(Self::Dollars),
            "thousands" | "whole thousands" | "whole_thousands" | "whole-thousands" => {
                Ok(Self::WholeThousands)
            }
            _ => Err(MoneyError::AmbiguousUnit(value.to_owned())),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceAmount {
    amount: Decimal,
    unit: SourceUnit,
}

impl SourceAmount {
    pub fn new(amount: Decimal, unit: SourceUnit) -> Self {
        Self { amount, unit }
    }

    pub fn parse(input: &str, unit: &str) -> Result<Self, MoneyError> {
        let unit = unit.parse()?;
        let amount = parse_amount(input)?;
        Ok(Self::new(amount, unit))
    }

    pub fn amount(&self) -> Decimal {
        self.amount
    }

    pub fn unit(&self) -> SourceUnit {
        self.unit
    }

    pub fn normalise(&self) -> Result<Money, MoneyError> {
        let amount = match self.unit {
            SourceUnit::Dollars => self.amount,
            SourceUnit::WholeThousands => exact_arithmetic::mul(self.amount, Decimal::from(1000))
                .map_err(|_| MoneyError::NormalisationOverflow)?,
        };
        Ok(Money::aud(amount))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Money {
    amount: Decimal,
    currency: Currency,
}

impl Money {
    pub fn aud(amount: Decimal) -> Self {
        Self {
            amount,
            currency: Currency::Aud,
        }
    }

    pub fn amount(&self) -> Decimal {
        self.amount
    }

    pub fn currency(&self) -> Currency {
        self.currency
    }

    pub fn display_dollars(&self) -> String {
        let rounded = self
            .amount
            .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
        let negative = rounded.is_sign_negative() && !rounded.is_zero();
        let formatted = format!("{:.2}", rounded.abs());
        let (whole, fraction) = formatted
            .split_once('.')
            .expect("fixed-precision decimal contains a decimal point");
        let sign = if negative { "-" } else { "" };

        format!("{sign}${}.{fraction}", group_thousands(whole))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatementSection {
    Income,
    Expense,
}

impl StatementSection {
    pub fn canonical_sign(&self, amount: Decimal) -> Decimal {
        match self {
            Self::Income | Self::Expense => amount,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MoneyError {
    #[error("amount is empty")]
    EmptyAmount,
    #[error("malformed amount: {0}")]
    MalformedAmount(String),
    #[error("source unit is missing; specify dollars or whole_thousands")]
    MissingUnit,
    #[error("ambiguous source unit `{0}`; specify dollars or whole_thousands")]
    AmbiguousUnit(String),
    #[error("source amount is not exactly representable as Decimal AUD dollars without rescaling")]
    NormalisationOverflow,
}

fn parse_amount(input: &str) -> Result<Decimal, MoneyError> {
    let input = input.trim();
    if input.is_empty() {
        return Err(MoneyError::EmptyAmount);
    }

    let (unsigned, parenthesised) = match (input.starts_with('('), input.ends_with(')')) {
        (true, true) => (&input[1..input.len() - 1], true),
        (false, false) => (input, false),
        _ => return Err(malformed_amount(input)),
    };

    if unsigned.is_empty()
        || (parenthesised && (unsigned.starts_with('+') || unsigned.starts_with('-')))
    {
        return Err(malformed_amount(input));
    }

    let (digits, negative) = if parenthesised {
        (unsigned, true)
    } else if let Some(digits) = unsigned.strip_prefix('-') {
        (digits, true)
    } else if let Some(digits) = unsigned.strip_prefix('+') {
        (digits, false)
    } else {
        (unsigned, false)
    };

    if digits.is_empty()
        || digits.starts_with('+')
        || digits.starts_with('-')
        || !has_valid_thousands_separators(digits)
    {
        return Err(malformed_amount(input));
    }

    let ungrouped = digits.replace(',', "");
    let magnitude = Decimal::from_str(&ungrouped).map_err(|_| malformed_amount(input))?;

    Ok(if negative { -magnitude } else { magnitude })
}

fn has_valid_thousands_separators(value: &str) -> bool {
    if !value.contains(',') {
        return true;
    }

    let mut decimal_parts = value.split('.');
    let whole = decimal_parts.next().unwrap_or_default();
    if decimal_parts.any(|part| part.contains(',')) {
        return false;
    }

    let mut groups = whole.split(',');
    let first = groups.next().unwrap_or_default();
    if first.is_empty() || first.len() > 3 || !first.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }

    groups.all(|group| group.len() == 3 && group.bytes().all(|byte| byte.is_ascii_digit()))
}

fn malformed_amount(input: &str) -> MoneyError {
    MoneyError::MalformedAmount(input.to_owned())
}

fn group_thousands(digits: &str) -> String {
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.bytes().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(char::from(digit));
    }
    grouped
}

#[cfg(test)]
mod tests {
    use super::{Money, MoneyError, SourceAmount, SourceUnit, StatementSection};
    use crate::scope::Currency;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;

    #[test]
    fn whole_thousands_normalise_to_aud_dollars() {
        let source = SourceAmount::new(dec!(125.5), SourceUnit::WholeThousands);

        let normalised = source.normalise().expect("valid normalisation");

        assert_eq!(normalised.amount(), dec!(125500));
        assert_eq!(normalised.currency(), Currency::Aud);
    }

    #[test]
    fn source_amount_and_unit_remain_available_after_normalisation() {
        let source = SourceAmount::new(dec!(125.5), SourceUnit::WholeThousands);

        let normalised = source.normalise().expect("valid normalisation");

        assert_eq!(source.amount(), dec!(125.5));
        assert_eq!(source.unit(), SourceUnit::WholeThousands);
        assert_eq!(normalised.amount(), dec!(125500));
    }

    #[test]
    fn whole_thousands_normalisation_succeeds_at_decimal_max_divided_by_scale() {
        let amount = Decimal::MAX / Decimal::from(1000);
        let expected = amount * Decimal::from(1000);
        let source = SourceAmount::new(amount, SourceUnit::WholeThousands);

        let normalised = source.normalise().expect("normalisation must succeed");

        assert_eq!(normalised.amount(), expected);
    }

    #[test]
    fn whole_thousands_normalisation_reports_decimal_overflow() {
        let source = SourceAmount::new(Decimal::MAX, SourceUnit::WholeThousands);

        assert_eq!(source.normalise(), Err(MoneyError::NormalisationOverflow));
    }

    #[test]
    fn accounting_expense_is_positive_and_credit_expense_is_negative() {
        assert_eq!(
            StatementSection::Expense.canonical_sign(dec!(1000)),
            dec!(1000)
        );
        assert_eq!(
            StatementSection::Expense.canonical_sign(dec!(-250)),
            dec!(-250)
        );
    }

    #[test]
    fn accounting_income_is_positive_and_contra_income_is_negative() {
        assert_eq!(
            StatementSection::Income.canonical_sign(dec!(1000)),
            dec!(1000)
        );
        assert_eq!(
            StatementSection::Income.canonical_sign(dec!(-250)),
            dec!(-250)
        );
    }

    #[test]
    fn display_rounding_does_not_change_stored_calculation_value() {
        let money = Money::aud(dec!(1000.005));

        assert_eq!(money.amount(), dec!(1000.005));
        assert_eq!(money.display_dollars(), "$1,000.01");
        assert_eq!(money.amount(), dec!(1000.005));
    }

    #[test]
    fn positive_display_uses_thousands_separators_and_two_decimal_places() {
        let money = Money::aud(dec!(1234567.8));

        assert_eq!(money.display_dollars(), "$1,234,567.80");
    }

    #[test]
    fn negative_display_places_the_sign_before_the_currency() {
        assert_eq!(Money::aud(dec!(-1250.5)).display_dollars(), "-$1,250.50");
        assert_eq!(Money::aud(dec!(-1000.005)).display_dollars(), "-$1,000.01");
    }

    #[test]
    fn parenthesised_negative_amount_parses() {
        let source = SourceAmount::parse("(1,250.50)", "dollars").expect("valid source amount");

        assert_eq!(source.amount(), dec!(-1250.50));
        assert_eq!(
            source.normalise().expect("valid normalisation").amount(),
            dec!(-1250.50)
        );
    }

    #[test]
    fn ordinary_signed_amounts_parse() {
        let positive = SourceAmount::parse("+1,250.50", "dollars").expect("valid positive amount");
        let negative = SourceAmount::parse("-1250.50", "dollars").expect("valid negative amount");

        assert_eq!(positive.amount(), dec!(1250.50));
        assert_eq!(negative.amount(), dec!(-1250.50));
    }

    #[test]
    fn repeated_or_mixed_leading_signs_are_rejected() {
        for input in ["--100", "-+100", "+-100", "++100"] {
            assert!(
                matches!(
                    SourceAmount::parse(input, "dollars"),
                    Err(MoneyError::MalformedAmount(_))
                ),
                "{input} must be rejected as a malformed amount"
            );
        }
    }

    #[test]
    fn malformed_amounts_are_rejected() {
        for input in ["not-an-amount", "1,23.45", "(1,250.50"] {
            assert!(matches!(
                SourceAmount::parse(input, "dollars"),
                Err(MoneyError::MalformedAmount(_))
            ));
        }
    }

    #[test]
    fn empty_amount_is_rejected_explicitly() {
        assert_eq!(
            SourceAmount::parse("  ", "dollars"),
            Err(MoneyError::EmptyAmount)
        );
    }

    #[test]
    fn ambiguous_and_missing_units_are_rejected() {
        assert!(matches!(
            SourceAmount::parse("100", "unspecified"),
            Err(MoneyError::AmbiguousUnit(_))
        ));
        assert_eq!(
            SourceAmount::parse("100", " "),
            Err(MoneyError::MissingUnit)
        );
    }
}
