use crate::exact_arithmetic;
use crate::money::{Money, MoneyError, SourceAmount, SourceUnit, StatementSection};
pub use crate::validation::{AccountDisposition, CompletenessReport, DispositionError};
use rust_decimal::Decimal;
use std::collections::HashSet;
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GstBasis {
    Exclusive,
    Inclusive,
    Outside,
    Mixed,
    Unresolved,
}

#[derive(Debug, Error)]
pub enum ImportError {
    #[error("CSV import failed: {0}")]
    Csv(#[from] csv::Error),
    #[error("required CSV column `{column}` is missing")]
    MissingColumn { column: &'static str },
    #[error("trial balance contains no rows; zero profit is not inferred")]
    EmptyTrialBalance,
    #[error("row {row}: account code is empty")]
    EmptyAccountCode { row: usize },
    #[error(
        "row {row}: duplicate account code `{account_code}`; remove the duplicate before import"
    )]
    DuplicateAccountCode { row: usize, account_code: String },
    #[error("row {row}: unknown statement section `{section}`; expected income or expense")]
    UnknownSection { row: usize, section: String },
    #[error("row {row} {field}: {source}")]
    Money {
        row: usize,
        field: &'static str,
        #[source]
        source: MoneyError,
    },
    #[error("row {row}: mixed source unit {found:?}; all rows must explicitly use {expected:?}")]
    MixedUnits {
        row: usize,
        expected: SourceUnit,
        found: SourceUnit,
    },
    #[error("GST basis is unresolved; resolve it explicitly before import")]
    UnresolvedGstBasis,
    #[error("mixed GST basis blocks import; split or resolve the source first")]
    MixedGstBasis,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalculationOperation {
    CurrentTotalIncome,
    CurrentTotalExpenses,
    CurrentAccountingProfit,
    ComparativeTotalIncome,
    ComparativeTotalExpenses,
    ComparativeAccountingProfit,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TrialBalanceError {
    #[error(
        "Decimal result is not exactly representable without rescaling while calculating {operation:?}"
    )]
    CalculationOverflow { operation: CalculationOperation },
    #[error(transparent)]
    Incomplete(#[from] CompletenessReport),
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DebitCreditError {
    #[error("debit and credit are both nonzero; provide only one side to avoid an ambiguous sign")]
    BothSidesNonZero,
    /// Defensive only: unreachable while the public contract permits just one nonzero side.
    /// Retained so arithmetic cannot panic or silently rescale if that contract ever changes.
    #[error("debit/credit conversion is not exactly representable as Decimal without rescaling")]
    CalculationOverflow,
}

/// Converts a one-sided debit/credit input to its canonical section sign.
///
/// Ambiguity takes precedence: two nonzero sides return [`DebitCreditError::BothSidesNonZero`]
/// before any conversion. Consequently, [`DebitCreditError::CalculationOverflow`] is unreachable
/// under the current contract and remains only as a defensive checked-arithmetic guard.
pub fn canonical_from_debit_credit(
    section: StatementSection,
    debit: Decimal,
    credit: Decimal,
) -> Result<Decimal, DebitCreditError> {
    if !debit.is_zero() && !credit.is_zero() {
        return Err(DebitCreditError::BothSidesNonZero);
    }

    match section {
        StatementSection::Income => exact_arithmetic::sub(credit, debit),
        StatementSection::Expense => exact_arithmetic::sub(debit, credit),
    }
    .map_err(|_| DebitCreditError::CalculationOverflow)
}

#[derive(Debug, Clone)]
pub struct TrialBalanceRow {
    account_code: String,
    description: String,
    section: StatementSection,
    current_source_amount: SourceAmount,
    current_amount: Money,
    comparative_source_amount: Option<SourceAmount>,
    comparative_amount: Option<Money>,
    note_reference: Option<String>,
    disposition: AccountDisposition,
}

impl TrialBalanceRow {
    pub fn account_code(&self) -> &str {
        &self.account_code
    }

    pub fn description(&self) -> &str {
        &self.description
    }

    pub fn section(&self) -> StatementSection {
        self.section
    }

    pub fn current_source_amount(&self) -> SourceAmount {
        self.current_source_amount
    }

    pub fn current_amount(&self) -> Money {
        self.current_amount
    }

    pub fn comparative_source_amount(&self) -> Option<SourceAmount> {
        self.comparative_source_amount
    }

    pub fn comparative_amount(&self) -> Option<Money> {
        self.comparative_amount
    }

    pub fn note_reference(&self) -> Option<&str> {
        self.note_reference.as_deref()
    }

    pub fn disposition(&self) -> &AccountDisposition {
        &self.disposition
    }
}

#[derive(Debug, Clone)]
pub struct TrialBalance {
    rows: Vec<TrialBalanceRow>,
    unit: SourceUnit,
    gst_basis: GstBasis,
}

impl TrialBalance {
    pub fn from_csv(input: &str, gst_basis: GstBasis) -> Result<Self, ImportError> {
        match gst_basis {
            GstBasis::Unresolved => return Err(ImportError::UnresolvedGstBasis),
            GstBasis::Mixed => return Err(ImportError::MixedGstBasis),
            GstBasis::Exclusive | GstBasis::Inclusive | GstBasis::Outside => {}
        }

        let mut reader = csv::ReaderBuilder::new()
            .trim(csv::Trim::All)
            .from_reader(input.as_bytes());
        let columns = CsvColumns::new(reader.headers()?)?;
        let mut rows = Vec::new();
        let mut account_codes = HashSet::new();
        let mut expected_unit = None;

        for (index, record) in reader.records().enumerate() {
            let record = record?;
            let row_number = index + 2;
            let account_code = record[columns.account_code].trim().to_owned();
            if account_code.is_empty() {
                return Err(ImportError::EmptyAccountCode { row: row_number });
            }
            if !account_codes.insert(account_code.clone()) {
                return Err(ImportError::DuplicateAccountCode {
                    row: row_number,
                    account_code,
                });
            }

            let unit_input = &record[columns.unit];
            let unit = unit_input
                .parse::<SourceUnit>()
                .map_err(|source| ImportError::Money {
                    row: row_number,
                    field: "unit",
                    source,
                })?;
            if let Some(expected) = expected_unit {
                if unit != expected {
                    return Err(ImportError::MixedUnits {
                        row: row_number,
                        expected,
                        found: unit,
                    });
                }
            } else {
                expected_unit = Some(unit);
            }

            let section_input = record[columns.section].trim();
            let section = match section_input.to_ascii_lowercase().as_str() {
                "income" => StatementSection::Income,
                "expense" => StatementSection::Expense,
                _ => {
                    return Err(ImportError::UnknownSection {
                        row: row_number,
                        section: section_input.to_owned(),
                    });
                }
            };

            let current_source_amount =
                SourceAmount::parse(&record[columns.current_amount], unit_input).map_err(
                    |source| ImportError::Money {
                        row: row_number,
                        field: "current_amount",
                        source,
                    },
                )?;
            let current_amount =
                current_source_amount
                    .normalise()
                    .map_err(|source| ImportError::Money {
                        row: row_number,
                        field: "current_amount",
                        source,
                    })?;

            let comparative_input = record[columns.comparative_amount].trim();
            let comparative_source_amount = if comparative_input.is_empty() {
                None
            } else {
                Some(
                    SourceAmount::parse(comparative_input, unit_input).map_err(|source| {
                        ImportError::Money {
                            row: row_number,
                            field: "comparative_amount",
                            source,
                        }
                    })?,
                )
            };
            let comparative_amount = comparative_source_amount
                .map(|source| {
                    source.normalise().map_err(|error| ImportError::Money {
                        row: row_number,
                        field: "comparative_amount",
                        source: error,
                    })
                })
                .transpose()?;

            let note_reference = record[columns.note_reference].trim();
            rows.push(TrialBalanceRow {
                account_code,
                description: record[columns.description].trim().to_owned(),
                section,
                current_source_amount,
                current_amount,
                comparative_source_amount,
                comparative_amount,
                note_reference: (!note_reference.is_empty()).then(|| note_reference.to_owned()),
                disposition: AccountDisposition::Unresolved,
            });
        }

        let unit = expected_unit.ok_or(ImportError::EmptyTrialBalance)?;
        Ok(Self {
            rows,
            unit,
            gst_basis,
        })
    }

    pub fn rows(&self) -> &[TrialBalanceRow] {
        &self.rows
    }

    pub fn row(&self, account_code: &str) -> Option<&TrialBalanceRow> {
        self.rows
            .iter()
            .find(|row| row.account_code == account_code.trim())
    }

    pub fn unit(&self) -> SourceUnit {
        self.unit
    }

    pub fn gst_basis(&self) -> GstBasis {
        self.gst_basis
    }

    pub fn set_disposition(
        &mut self,
        account_code: &str,
        disposition: AccountDisposition,
    ) -> Result<(), DispositionError> {
        disposition.validate()?;
        let row = self
            .rows
            .iter_mut()
            .find(|row| row.account_code == account_code.trim())
            .ok_or_else(|| DispositionError::UnknownAccountCode(account_code.trim().to_owned()))?;
        row.disposition = disposition;
        Ok(())
    }

    pub fn completeness_report(&self) -> CompletenessReport {
        let mut included_count = 0;
        let mut excluded_count = 0;
        let mut unresolved_account_codes = Vec::new();

        for row in &self.rows {
            match row.disposition {
                AccountDisposition::Included { .. } => included_count += 1,
                AccountDisposition::Excluded { .. } => excluded_count += 1,
                AccountDisposition::Unresolved => {
                    unresolved_account_codes.push(row.account_code.clone());
                }
            }
        }

        CompletenessReport::new(included_count, excluded_count, unresolved_account_codes)
    }

    pub fn validate_for_submission(&self) -> Result<(), CompletenessReport> {
        let report = self.completeness_report();
        if report.is_complete() {
            Ok(())
        } else {
            Err(report)
        }
    }

    pub fn total_income(&self) -> Result<Money, TrialBalanceError> {
        self.current_total(StatementSection::Income)
    }

    pub fn total_expenses(&self) -> Result<Money, TrialBalanceError> {
        self.current_total(StatementSection::Expense)
    }

    pub fn accounting_profit(&self) -> Result<Money, TrialBalanceError> {
        let income = self.total_income()?.amount();
        let expenses = self.total_expenses()?.amount();
        let amount = exact_arithmetic::sub(income, expenses).map_err(|_| {
            TrialBalanceError::CalculationOverflow {
                operation: CalculationOperation::CurrentAccountingProfit,
            }
        })?;
        Ok(Money::aud(amount))
    }

    pub fn final_accounting_profit(&self) -> Result<Money, TrialBalanceError> {
        self.validate_for_submission()?;
        self.accounting_profit()
    }

    pub fn comparative_total_income(&self) -> Result<Option<Money>, TrialBalanceError> {
        self.comparative_total(StatementSection::Income)
    }

    pub fn comparative_total_expenses(&self) -> Result<Option<Money>, TrialBalanceError> {
        self.comparative_total(StatementSection::Expense)
    }

    pub fn comparative_accounting_profit(&self) -> Result<Option<Money>, TrialBalanceError> {
        let Some(income) = self.comparative_total_income()? else {
            return Ok(None);
        };
        let Some(expenses) = self.comparative_total_expenses()? else {
            return Ok(None);
        };
        let amount = exact_arithmetic::sub(income.amount(), expenses.amount()).map_err(|_| {
            TrialBalanceError::CalculationOverflow {
                operation: CalculationOperation::ComparativeAccountingProfit,
            }
        })?;
        Ok(Some(Money::aud(amount)))
    }

    fn current_total(&self, section: StatementSection) -> Result<Money, TrialBalanceError> {
        let operation = match section {
            StatementSection::Income => CalculationOperation::CurrentTotalIncome,
            StatementSection::Expense => CalculationOperation::CurrentTotalExpenses,
        };
        let amount = exact_arithmetic::exact_sum(
            self.rows
                .iter()
                .filter(|row| row.section == section)
                .map(|row| row.current_amount.amount()),
        )
        .map_err(|_| TrialBalanceError::CalculationOverflow { operation })?;
        Ok(Money::aud(amount))
    }

    fn comparative_total(
        &self,
        section: StatementSection,
    ) -> Result<Option<Money>, TrialBalanceError> {
        let operation = match section {
            StatementSection::Income => CalculationOperation::ComparativeTotalIncome,
            StatementSection::Expense => CalculationOperation::ComparativeTotalExpenses,
        };
        let amounts = self
            .rows
            .iter()
            .filter(|row| row.section == section)
            .map(|row| row.comparative_amount.map(|amount| amount.amount()))
            .collect::<Option<Vec<_>>>();
        let Some(amounts) = amounts else {
            return Ok(None);
        };
        let amount = exact_arithmetic::exact_sum(amounts)
            .map_err(|_| TrialBalanceError::CalculationOverflow { operation })?;
        Ok(Some(Money::aud(amount)))
    }
}

struct CsvColumns {
    account_code: usize,
    description: usize,
    section: usize,
    current_amount: usize,
    comparative_amount: usize,
    unit: usize,
    note_reference: usize,
}

impl CsvColumns {
    fn new(headers: &csv::StringRecord) -> Result<Self, ImportError> {
        Ok(Self {
            account_code: Self::find(headers, "account_code")?,
            description: Self::find(headers, "description")?,
            section: Self::find(headers, "section")?,
            current_amount: Self::find(headers, "current_amount")?,
            comparative_amount: Self::find(headers, "comparative_amount")?,
            unit: Self::find(headers, "unit")?,
            note_reference: Self::find(headers, "note_reference")?,
        })
    }

    fn find(headers: &csv::StringRecord, column: &'static str) -> Result<usize, ImportError> {
        headers
            .iter()
            .position(|header| header == column)
            .ok_or(ImportError::MissingColumn { column })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AccountDisposition, DebitCreditError, GstBasis, ImportError, TrialBalance,
        TrialBalanceError, canonical_from_debit_credit,
    };
    use crate::money::{MoneyError, SourceUnit, StatementSection};
    use crate::validation::DispositionError;
    use rust_decimal_macros::dec;

    fn import(csv: &str) -> TrialBalance {
        TrialBalance::from_csv(csv, GstBasis::Exclusive).expect("valid trial balance")
    }

    fn resolve_all(trial_balance: &mut TrialBalance) {
        let account_codes = trial_balance
            .rows()
            .iter()
            .map(|row| row.account_code().to_owned())
            .collect::<Vec<_>>();

        for account_code in account_codes {
            trial_balance
                .set_disposition(
                    &account_code,
                    AccountDisposition::included(format!("canonical.{account_code}"))
                        .expect("valid canonical mapping"),
                )
                .expect("known account");
        }
    }

    #[test]
    fn dollar_import_preserves_source_and_normalised_amounts() {
        let trial_balance = import(
            "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
             4000,Sales,InCoMe,1250.25,1100.50,dollars,3\n",
        );
        let row = trial_balance.row("4000").expect("imported row");

        assert_eq!(row.description(), "Sales");
        assert_eq!(row.section(), StatementSection::Income);
        assert_eq!(row.current_source_amount().amount(), dec!(1250.25));
        assert_eq!(row.current_source_amount().unit(), SourceUnit::Dollars);
        assert_eq!(row.current_amount().amount(), dec!(1250.25));
        assert_eq!(
            row.comparative_source_amount()
                .expect("comparative source")
                .amount(),
            dec!(1100.50)
        );
        assert_eq!(row.note_reference(), Some("3"));
    }

    #[test]
    fn whole_thousands_normalise_without_changing_source_amounts() {
        let trial_balance = import(
            "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
             4000,Sales,income,125.5,100,whole_thousands,\n",
        );
        let row = trial_balance.row("4000").expect("imported row");

        assert_eq!(row.current_source_amount().amount(), dec!(125.5));
        assert_eq!(
            row.current_source_amount().unit(),
            SourceUnit::WholeThousands
        );
        assert_eq!(row.current_amount().amount(), dec!(125500));
        assert_eq!(
            row.comparative_amount().expect("comparative").amount(),
            dec!(100000)
        );
    }

    #[test]
    fn empty_comparative_is_absent_without_becoming_zero() {
        let trial_balance = import(
            "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
             5000,Cost of sales,expense,720000,,dollars,\n",
        );
        let row = trial_balance.row("5000").expect("imported row");

        assert!(row.comparative_source_amount().is_none());
        assert!(row.comparative_amount().is_none());
        assert_eq!(trial_balance.comparative_accounting_profit(), Ok(None));
        assert_eq!(row.current_amount().amount(), dec!(720000));
    }

    #[test]
    fn missing_current_amount_is_an_actionable_error() {
        let error = TrialBalance::from_csv(
            "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
             4000,Sales,income,,100,dollars,\n",
            GstBasis::Exclusive,
        )
        .expect_err("current amount is mandatory");

        assert!(matches!(
            error,
            ImportError::Money {
                field: "current_amount",
                source: MoneyError::EmptyAmount,
                ..
            }
        ));
    }

    #[test]
    fn unknown_statement_section_is_rejected() {
        let error = TrialBalance::from_csv(
            "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
             4000,Sales,other income,100,,dollars,\n",
            GstBasis::Exclusive,
        )
        .expect_err("unknown sections must not be inferred");

        assert!(matches!(
            error,
            ImportError::UnknownSection { ref section, .. } if section == "other income"
        ));
    }

    #[test]
    fn debit_credit_helper_uses_section_canonical_signs() {
        assert_eq!(
            canonical_from_debit_credit(StatementSection::Income, dec!(0), dec!(1250)),
            Ok(dec!(1250))
        );
        assert_eq!(
            canonical_from_debit_credit(StatementSection::Income, dec!(250), dec!(0)),
            Ok(dec!(-250))
        );
        assert_eq!(
            canonical_from_debit_credit(StatementSection::Expense, dec!(720), dec!(0)),
            Ok(dec!(720))
        );
        assert_eq!(
            canonical_from_debit_credit(StatementSection::Expense, dec!(0), dec!(40)),
            Ok(dec!(-40))
        );
    }

    #[test]
    fn both_nonzero_debit_and_credit_are_ambiguous() {
        assert_eq!(
            canonical_from_debit_credit(StatementSection::Income, dec!(1), dec!(1)),
            Err(DebitCreditError::BothSidesNonZero)
        );
        assert_eq!(
            canonical_from_debit_credit(StatementSection::Expense, dec!(-1), dec!(2)),
            Err(DebitCreditError::BothSidesNonZero)
        );
    }

    #[test]
    fn unresolved_accounts_block_final_profit_and_submission_with_codes() {
        let mut trial_balance = import(
            "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
             4000,Sales,income,1000,,dollars,\n\
             6000,Depreciation,expense,100,,dollars,\n\
             6100,Fines,expense,20,,dollars,\n",
        );
        trial_balance
            .set_disposition(
                "4000",
                AccountDisposition::included("revenue.sales").expect("valid mapping"),
            )
            .expect("known account");

        assert_eq!(
            trial_balance
                .accounting_profit()
                .expect("valid draft profit")
                .amount(),
            dec!(880)
        );
        let error = trial_balance
            .final_accounting_profit()
            .expect_err("unresolved accounts block final profit");
        let TrialBalanceError::Incomplete(report) = error else {
            panic!("expected an incomplete-disposition error");
        };
        assert_eq!(
            report.unresolved_account_codes(),
            &["6000".to_owned(), "6100".to_owned()]
        );
        assert!(report.to_string().contains("6000"));
        assert!(report.to_string().contains("6100"));

        let submission_error = trial_balance
            .validate_for_submission()
            .expect_err("unresolved accounts block submission");
        assert_eq!(
            submission_error.unresolved_account_codes(),
            &["6000".to_owned(), "6100".to_owned()]
        );
    }

    #[test]
    fn included_disposition_retains_nonempty_canonical_mapping() {
        let mut trial_balance = import(
            "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
             4000,Sales,income,1000,,dollars,\n",
        );

        trial_balance
            .set_disposition(
                "4000",
                AccountDisposition::included("  revenue.sales  ").expect("valid mapping"),
            )
            .expect("known account");

        assert_eq!(
            trial_balance
                .row("4000")
                .expect("row")
                .disposition()
                .canonical_account_code(),
            Some("revenue.sales")
        );
        assert_eq!(trial_balance.completeness_report().included_count(), 1);
        assert!(trial_balance.completeness_report().is_complete());
    }

    #[test]
    fn included_disposition_rejects_blank_canonical_mapping() {
        assert_eq!(
            AccountDisposition::included(" \t "),
            Err(DispositionError::EmptyCanonicalAccountCode)
        );

        let mut trial_balance = import(
            "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
             4000,Sales,income,1000,,dollars,\n",
        );
        let result = trial_balance.set_disposition(
            "4000",
            AccountDisposition::Included {
                canonical_account_code: String::new(),
            },
        );
        assert_eq!(result, Err(DispositionError::EmptyCanonicalAccountCode));
        assert_eq!(
            trial_balance
                .completeness_report()
                .unresolved_account_codes(),
            &["4000".to_owned()]
        );
    }

    #[test]
    fn excluded_rows_require_reason_and_remain_in_accounting_profit() {
        let mut trial_balance = import(include_str!("../../../fixtures/trial-balance-2025-26.csv"));
        resolve_all(&mut trial_balance);

        for account_code in ["6000", "6100"] {
            trial_balance
                .set_disposition(
                    account_code,
                    AccountDisposition::excluded("  No further reconciliation treatment  ")
                        .expect("documented exclusion"),
                )
                .expect("known account");
        }

        assert_eq!(
            trial_balance
                .row("6000")
                .expect("row")
                .disposition()
                .exclusion_reason(),
            Some("No further reconciliation treatment")
        );
        assert_eq!(
            trial_balance
                .final_accounting_profit()
                .expect("all dispositions resolved")
                .amount(),
            dec!(485000)
        );
        assert_eq!(trial_balance.completeness_report().excluded_count(), 2);
    }

    #[test]
    fn excluded_disposition_rejects_blank_reason() {
        assert_eq!(
            AccountDisposition::excluded(" \n "),
            Err(DispositionError::EmptyExclusionReason)
        );
    }

    #[test]
    fn duplicate_account_codes_are_rejected_before_double_counting() {
        let error = TrialBalance::from_csv(
            "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
             4000,Sales,income,1000,,dollars,\n\
             4000,Sales again,income,1000,,dollars,\n",
            GstBasis::Exclusive,
        )
        .expect_err("duplicates must not be imported");

        assert!(matches!(
            error,
            ImportError::DuplicateAccountCode { ref account_code, .. }
                if account_code == "4000"
        ));
    }

    #[test]
    fn profit_is_exact_decimal_income_minus_all_expenses() {
        let trial_balance = import(
            "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
             4000,Sales,income,0.30,,dollars,\n\
             5000,Cost of sales,expense,0.10,,dollars,\n\
             6000,Other expense,expense,0.10,,dollars,\n",
        );

        assert_eq!(
            trial_balance
                .total_income()
                .expect("valid income total")
                .amount(),
            dec!(0.30)
        );
        assert_eq!(
            trial_balance
                .total_expenses()
                .expect("valid expense total")
                .amount(),
            dec!(0.20)
        );
        assert_eq!(
            trial_balance
                .accounting_profit()
                .expect("valid profit")
                .amount(),
            dec!(0.10)
        );
    }

    #[test]
    fn comparative_totals_work_when_comparative_amounts_are_present() {
        let trial_balance = import(include_str!("../../../fixtures/trial-balance-2025-26.csv"));

        assert_eq!(
            trial_balance
                .comparative_total_income()
                .expect("valid comparative income")
                .expect("complete comparative income")
                .amount(),
            dec!(1100000)
        );
        assert_eq!(
            trial_balance
                .comparative_total_expenses()
                .expect("valid comparative expenses")
                .expect("complete comparative expenses")
                .amount(),
            dec!(685000)
        );
        assert_eq!(
            trial_balance
                .comparative_accounting_profit()
                .expect("valid comparative profit")
                .expect("complete comparatives")
                .amount(),
            dec!(415000)
        );
    }

    #[test]
    fn mixed_units_are_rejected_explicitly() {
        let error = TrialBalance::from_csv(
            "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
             4000,Sales,income,1000,,dollars,\n\
             5000,Cost of sales,expense,1,,whole_thousands,\n",
            GstBasis::Exclusive,
        )
        .expect_err("mixed units must not be normalised silently");

        assert!(matches!(
            error,
            ImportError::MixedUnits {
                expected: SourceUnit::Dollars,
                found: SourceUnit::WholeThousands,
                ..
            }
        ));
    }

    #[test]
    fn missing_unit_is_an_actionable_error() {
        let error = TrialBalance::from_csv(
            "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
             4000,Sales,income,1000,,,\n",
            GstBasis::Exclusive,
        )
        .expect_err("unit is mandatory on every row");

        assert!(matches!(
            error,
            ImportError::Money {
                field: "unit",
                source: MoneyError::MissingUnit,
                ..
            }
        ));
    }

    #[test]
    fn ambiguous_unit_is_an_actionable_error() {
        let error = TrialBalance::from_csv(
            "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
             4000,Sales,income,1000,,unspecified,\n",
            GstBasis::Exclusive,
        )
        .expect_err("ambiguous units must be resolved");

        assert!(matches!(
            error,
            ImportError::Money {
                field: "unit",
                source: MoneyError::AmbiguousUnit(_),
                ..
            }
        ));
    }

    #[test]
    fn unresolved_and_mixed_gst_bases_block_import() {
        let csv = "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
                   4000,Sales,income,1000,,dollars,\n";

        assert!(matches!(
            TrialBalance::from_csv(csv, GstBasis::Unresolved),
            Err(ImportError::UnresolvedGstBasis)
        ));
        assert!(matches!(
            TrialBalance::from_csv(csv, GstBasis::Mixed),
            Err(ImportError::MixedGstBasis)
        ));
    }

    #[test]
    fn exclusive_gst_basis_is_accepted_without_gst_recalculation() {
        let trial_balance = import(
            "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n\
             4000,Sales,income,1100,,dollars,\n",
        );

        assert_eq!(trial_balance.gst_basis(), GstBasis::Exclusive);
        assert_eq!(
            trial_balance
                .row("4000")
                .expect("row")
                .current_amount()
                .amount(),
            dec!(1100)
        );
    }

    #[test]
    fn empty_import_is_rejected_instead_of_producing_zero_profit() {
        let error = TrialBalance::from_csv(
            "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n",
            GstBasis::Exclusive,
        )
        .expect_err("an empty statement is not zero profit");

        assert!(matches!(error, ImportError::EmptyTrialBalance));
    }

    #[test]
    fn fixture_import_preserves_all_rows_and_calculates_statement_totals() {
        let mut trial_balance = import(include_str!("../../../fixtures/trial-balance-2025-26.csv"));

        assert_eq!(trial_balance.rows().len(), 4);
        assert_eq!(trial_balance.unit(), SourceUnit::Dollars);
        assert_eq!(
            trial_balance
                .total_income()
                .expect("valid income total")
                .amount(),
            dec!(1250000)
        );
        assert_eq!(
            trial_balance
                .total_expenses()
                .expect("valid expense total")
                .amount(),
            dec!(765000)
        );
        assert_eq!(
            trial_balance
                .accounting_profit()
                .expect("valid draft profit")
                .amount(),
            dec!(485000)
        );
        assert_eq!(
            trial_balance
                .completeness_report()
                .unresolved_account_codes(),
            &[
                "4000".to_owned(),
                "5000".to_owned(),
                "6000".to_owned(),
                "6100".to_owned()
            ]
        );

        resolve_all(&mut trial_balance);
        assert_eq!(
            trial_balance
                .final_accounting_profit()
                .expect("complete disposition")
                .amount(),
            dec!(485000)
        );
    }

    mod overflow_regressions {
        use super::import;
        use crate::money::StatementSection;
        use crate::trial_balance::{
            CalculationOperation, DebitCreditError, TrialBalanceError, canonical_from_debit_credit,
        };
        use rust_decimal::Decimal;
        use rust_decimal_macros::dec;

        const HEADER: &str = "account_code,description,section,current_amount,comparative_amount,unit,note_reference\n";

        #[test]
        fn current_aggregate_addition_returns_overflow_instead_of_panicking() {
            let max = Decimal::MAX;
            let csv = format!(
                "{HEADER}4000,Sales,income,{max},,dollars,\n4001,Other income,income,{max},,dollars,\n"
            );
            let trial_balance = import(&csv);

            assert_eq!(
                trial_balance.total_income(),
                Err(TrialBalanceError::CalculationOverflow {
                    operation: CalculationOperation::CurrentTotalIncome,
                })
            );
        }

        #[test]
        fn comparative_aggregate_addition_returns_overflow_instead_of_panicking() {
            let max = Decimal::MAX;
            let csv = format!(
                "{HEADER}4000,Sales,income,0,{max},dollars,\n4001,Other income,income,0,{max},dollars,\n"
            );
            let trial_balance = import(&csv);

            assert_eq!(
                trial_balance.comparative_total_income(),
                Err(TrialBalanceError::CalculationOverflow {
                    operation: CalculationOperation::ComparativeTotalIncome,
                })
            );
        }

        #[test]
        fn current_profit_subtraction_returns_overflow_instead_of_panicking() {
            let max = Decimal::MAX;
            let csv = format!(
                "{HEADER}4000,Sales,income,{max},,dollars,\n5000,Contra expense,expense,-1,,dollars,\n"
            );
            let trial_balance = import(&csv);

            assert_eq!(
                trial_balance.accounting_profit(),
                Err(TrialBalanceError::CalculationOverflow {
                    operation: CalculationOperation::CurrentAccountingProfit,
                })
            );
        }

        #[test]
        fn comparative_profit_subtraction_returns_overflow_instead_of_panicking() {
            let max = Decimal::MAX;
            let csv = format!(
                "{HEADER}4000,Sales,income,0,{max},dollars,\n5000,Contra expense,expense,0,-1,dollars,\n"
            );
            let trial_balance = import(&csv);

            assert_eq!(
                trial_balance.comparative_accounting_profit(),
                Err(TrialBalanceError::CalculationOverflow {
                    operation: CalculationOperation::ComparativeAccountingProfit,
                })
            );
        }

        #[test]
        fn debit_credit_conversion_preserves_decimal_min_boundary_without_panicking() {
            assert_eq!(
                canonical_from_debit_credit(StatementSection::Income, Decimal::MIN, Decimal::ZERO,),
                Ok(Decimal::MAX)
            );
        }

        #[test]
        fn debit_credit_ambiguity_precedes_conversion_overflow() {
            assert_eq!(
                canonical_from_debit_credit(StatementSection::Income, Decimal::MIN, Decimal::ONE),
                Err(DebitCreditError::BothSidesNonZero)
            );
        }

        #[test]
        fn trial_balance_totals_defer_conversion_for_both_row_orders() {
            let x = dec!(7922816251426433759354395033.4);
            let expected = dec!(7922816251426433759354395033.5);
            for amounts in [[x, dec!(0.05), dec!(0.05)], [dec!(0.05), dec!(0.05), x]] {
                let rows = amounts
                    .iter()
                    .enumerate()
                    .map(|(index, amount)| {
                        format!("{},Sales,income,{amount},{amount},dollars,", 4000 + index)
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                let trial_balance = import(&format!("{HEADER}{rows}\n"));

                assert_eq!(
                    trial_balance
                        .total_income()
                        .expect("full current sequence is exactly representable")
                        .amount(),
                    expected
                );
                assert_eq!(
                    trial_balance
                        .comparative_total_income()
                        .expect("full comparative sequence is exactly representable")
                        .expect("comparatives are present")
                        .amount(),
                    expected
                );
            }
        }
    }
}
