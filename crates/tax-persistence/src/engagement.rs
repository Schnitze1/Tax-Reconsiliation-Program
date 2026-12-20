use std::{collections::HashMap, collections::HashSet, str::FromStr};

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde_json::json;
use sqlx::{FromRow, PgPool, Postgres, Transaction, types::Json};
use tax_domain::{
    adjustment::{
        AdjustmentComponent, AdjustmentDirection, AdjustmentError, AdjustmentGroup, AdjustmentKind,
        CalculationStatus, ComponentProvenance, DependencyRevision, DifferenceClassification,
        ReviewState, TaxableDisposalType, ValueOrigin,
    },
    bre::{BreAssessment, BreError, BreInput, BreStatus, evaluate},
    company_rules::{FY2025_26_RULE_PACK, company_rule_pack},
    scope::{Currency, EntityKind, GroupStatus, IncomePeriod},
    trial_balance::{AccountDisposition, DispositionError, GstBasis, ImportError, TrialBalance},
};
use thiserror::Error;
use uuid::Uuid;

use crate::{
    SessionContext,
    workspace::{
        DemoEngagement, StoredAdjustmentGroup, TRIAL_BALANCE_DEPENDENCY_KEY, default_bre_input,
    },
};

#[derive(Debug, Error)]
pub enum EngagementRepositoryError {
    #[error("the engagement was not found or is not accessible")]
    EngagementNotFound,
    #[error("a valid session with financial write access is required")]
    AccessDenied,
    #[error("management acceptance requires a client organisation admin or preparer")]
    ManagementAcceptanceDenied,
    #[error("trial-balance revision conflict: expected {expected}, current {actual}")]
    RevisionConflict { expected: u64, actual: u64 },
    #[error("at least one account disposition update is required")]
    EmptyDispositionBatch,
    #[error("disposition account code must not be blank")]
    BlankDispositionAccount,
    #[error("duplicate disposition account code `{0}` in one batch")]
    DuplicateDispositionAccount(String),
    #[error("adjustment group key `{0}` already exists")]
    DuplicateAdjustmentGroup(String),
    #[error("adjustment dependency key must not be blank")]
    BlankDependencyKey,
    #[error("trial-balance dependency revision mismatch: provided {provided}, current {current}")]
    DependencyRevisionMismatch { provided: u64, current: u64 },
    #[error("adjustment group is invalid: {0:?}")]
    InvalidAdjustmentGroup(Vec<String>),
    #[error("trial-balance revision cannot be incremented without overflow")]
    RevisionOverflow,
    #[error("stored financial state is inconsistent: {0}")]
    InconsistentState(String),
    #[error(transparent)]
    TrialBalanceImport(#[from] ImportError),
    #[error(transparent)]
    Disposition(#[from] DispositionError),
    #[error(transparent)]
    Adjustment(#[from] AdjustmentError),
    #[error(transparent)]
    Bre(#[from] BreError),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

#[derive(Clone)]
pub struct EngagementRepository {
    pool: PgPool,
}

pub type PostgresEngagementRepository = EngagementRepository;
pub type DispositionUpdate = (String, AccountDisposition);

impl EngagementRepository {
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    #[must_use]
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    pub async fn load_workspace(
        &self,
        session_id: Uuid,
        engagement_id: Uuid,
    ) -> Result<DemoEngagement, EngagementRepositoryError> {
        let mut transaction = SessionContext::new(session_id).begin(&self.pool).await?;
        current_user(&mut transaction).await?;
        let workspace = load_workspace_in_transaction(&mut transaction, engagement_id).await?;
        transaction.commit().await?;
        Ok(workspace)
    }

    pub async fn import_trial_balance(
        &self,
        session_id: Uuid,
        engagement_id: Uuid,
        source_csv: &str,
        gst_basis: GstBasis,
    ) -> Result<DemoEngagement, EngagementRepositoryError> {
        // Parse before writing. The exact original CSV is still persisted; this
        // validated parse is used only to create the initial unresolved rows.
        let imported = TrialBalance::from_csv(source_csv, gst_basis)?;
        let (mut transaction, actor, _engagement) =
            self.begin_write(session_id, engagement_id).await?;
        // The database function is the sole writer of the source revision,
        // engagement revision, matching dependency snapshots, and import audit.
        // Dispositions stay in this outer transaction so any later failure rolls
        // back the complete import, including the function's writes.
        let (revision_id, revision): (Uuid, i64) = sqlx::query_as(
            "SELECT revision_id, revision FROM public.import_trial_balance($1, $2, $3, $4)",
        )
        .bind(engagement_id)
        .bind(source_csv)
        .bind(gst_basis_name(gst_basis))
        .bind(actor)
        .fetch_one(&mut *transaction)
        .await?;
        nonnegative_revision(revision)?;

        for row in imported.rows() {
            sqlx::query(
                "INSERT INTO public.trial_balance_dispositions \
                 (revision_id, account_code, status) VALUES ($1, $2, 'unresolved')",
            )
            .bind(revision_id)
            .bind(row.account_code())
            .execute(&mut *transaction)
            .await?;
        }

        let workspace = load_workspace_in_transaction(&mut transaction, engagement_id).await?;
        transaction.commit().await?;
        Ok(workspace)
    }

    pub async fn update_dispositions(
        &self,
        session_id: Uuid,
        engagement_id: Uuid,
        expected_revision: u64,
        updates: Vec<DispositionUpdate>,
    ) -> Result<DemoEngagement, EngagementRepositoryError> {
        if updates.is_empty() {
            return Err(EngagementRepositoryError::EmptyDispositionBatch);
        }
        let mut account_codes = HashSet::new();
        let mut normalized = Vec::with_capacity(updates.len());
        for (account_code, disposition) in updates {
            let account_code = account_code.trim().to_owned();
            if account_code.is_empty() {
                return Err(EngagementRepositoryError::BlankDispositionAccount);
            }
            if !account_codes.insert(account_code.clone()) {
                return Err(EngagementRepositoryError::DuplicateDispositionAccount(
                    account_code,
                ));
            }
            normalized.push((account_code, normalize_disposition(disposition)?));
        }

        let (mut transaction, actor, engagement) =
            self.begin_write(session_id, engagement_id).await?;
        let current_revision = engagement.revision()?;
        if current_revision != expected_revision {
            return Err(EngagementRepositoryError::RevisionConflict {
                expected: expected_revision,
                actual: current_revision,
            });
        }
        let mut loaded = load_trial_balance(&mut transaction, engagement_id)
            .await?
            .ok_or_else(|| {
                EngagementRepositoryError::InconsistentState(
                    "a nonzero revision has no source revision".to_owned(),
                )
            })?;

        // Validate every account and disposition against the authoritative CSV
        // before issuing the first mutation, so a bad batch has no partial effect.
        for (account_code, disposition) in &normalized {
            loaded
                .trial_balance
                .set_disposition(account_code, disposition.clone())?;
        }

        for (account_code, disposition) in &normalized {
            let (status, canonical, reason) = disposition_parts(disposition);
            sqlx::query(
                "INSERT INTO public.trial_balance_dispositions \
                 (revision_id, account_code, status, canonical_account, exclusion_reason) \
                 VALUES ($1, $2, $3, $4, $5) \
                 ON CONFLICT (revision_id, account_code) DO UPDATE \
                 SET status = EXCLUDED.status, \
                     canonical_account = EXCLUDED.canonical_account, \
                     exclusion_reason = EXCLUDED.exclusion_reason, \
                     updated_at = statement_timestamp()",
            )
            .bind(loaded.revision_id)
            .bind(account_code)
            .bind(status)
            .bind(canonical)
            .bind(reason)
            .execute(&mut *transaction)
            .await?;
        }

        insert_audit(
            &mut transaction,
            engagement_id,
            actor,
            "trial_balance.dispositions_updated",
            json!({"revision": current_revision, "account_codes": account_codes}),
        )
        .await?;
        let workspace = load_workspace_in_transaction(&mut transaction, engagement_id).await?;
        transaction.commit().await?;
        Ok(workspace)
    }

    pub async fn create_adjustment_group(
        &self,
        session_id: Uuid,
        engagement_id: Uuid,
        group: AdjustmentGroup,
        management_accepted: bool,
    ) -> Result<DemoEngagement, EngagementRepositoryError> {
        let dependency = group.dependency().clone();
        if dependency.key().trim().is_empty() {
            return Err(EngagementRepositoryError::BlankDependencyKey);
        }
        let dependency =
            DependencyRevision::new(dependency.key().trim().to_owned(), dependency.revision());
        // Creation always starts as a new draft; only the explicit, separately
        // authorized argument can turn it into management acceptance.
        let mut group =
            AdjustmentGroup::new(group.key(), dependency.clone(), group.components().to_vec())?;
        let validation_errors = group.validation_errors();
        if !validation_errors.is_empty() {
            return Err(EngagementRepositoryError::InvalidAdjustmentGroup(
                validation_errors.iter().map(ToString::to_string).collect(),
            ));
        }

        let (mut transaction, actor, engagement, can_accept) = self
            .begin_write_with_acceptance(session_id, engagement_id)
            .await?;
        if management_accepted && !can_accept {
            return Err(EngagementRepositoryError::ManagementAcceptanceDenied);
        }
        if dependency.key() == TRIAL_BALANCE_DEPENDENCY_KEY
            && dependency.revision() != engagement.revision()?
        {
            return Err(EngagementRepositoryError::DependencyRevisionMismatch {
                provided: dependency.revision(),
                current: engagement.revision()?,
            });
        }
        let duplicate: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM public.adjustment_groups \
             WHERE engagement_id = $1 AND key = $2)",
        )
        .bind(engagement_id)
        .bind(group.key())
        .fetch_one(&mut *transaction)
        .await?;
        if duplicate {
            return Err(EngagementRepositoryError::DuplicateAdjustmentGroup(
                group.key().to_owned(),
            ));
        }

        if management_accepted {
            group.accept();
        }
        let accepted_revision = group
            .accepted_dependency()
            .map(|accepted| revision_to_i64(accepted.revision()))
            .transpose()?;
        let review_state = review_state_name(group.review_state());
        let group_id: Uuid = sqlx::query_scalar(
            "INSERT INTO public.adjustment_groups \
             (engagement_id, key, dependency_key, dependency_revision, accepted_revision, \
              management_accepted, review_state, created_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
        )
        .bind(engagement_id)
        .bind(group.key())
        .bind(dependency.key())
        .bind(revision_to_i64(dependency.revision())?)
        .bind(accepted_revision)
        .bind(management_accepted)
        .bind(review_state)
        .bind(actor)
        .fetch_one(&mut *transaction)
        .await?;

        for (position, component) in group.components().iter().enumerate() {
            let position = i32::try_from(position).map_err(|_| {
                EngagementRepositoryError::InconsistentState(
                    "too many components in one adjustment group".to_owned(),
                )
            })?;
            sqlx::query(
                "INSERT INTO public.adjustment_components \
                 (group_id, key, position, kind, amount, direction, classification, origin, \
                  calculation_status, evidence_reference, disposal_type) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
            )
            .bind(group_id)
            .bind(component.key())
            .bind(position)
            .bind(adjustment_kind_name(component.kind()))
            .bind(component.amount().to_string())
            .bind(direction_name(component.direction()))
            .bind(classification_name(component.classification()))
            .bind(origin_name(component.origin()))
            .bind(calculation_status_name(component.calculation_status()))
            .bind(component.evidence_reference())
            .bind(component.taxable_disposal_type().map(disposal_type_name))
            .execute(&mut *transaction)
            .await?;
        }

        insert_audit(
            &mut transaction,
            engagement_id,
            actor,
            "adjustment_group.created",
            json!({"group_key": group.key(), "management_accepted": management_accepted}),
        )
        .await?;
        let workspace = load_workspace_in_transaction(&mut transaction, engagement_id).await?;
        transaction.commit().await?;
        Ok(workspace)
    }

    pub async fn assess_bre(
        &self,
        session_id: Uuid,
        engagement_id: Uuid,
        input: BreInput,
    ) -> Result<DemoEngagement, EngagementRepositoryError> {
        let assessment = evaluate(&input)?;
        let (mut transaction, actor, _engagement) =
            self.begin_write(session_id, engagement_id).await?;
        sqlx::query(
            "INSERT INTO public.bre_assessments \
             (engagement_id, rule_version, status, reasons, missing_fields, passive_ratio, \
              aggregated_turnover, assessable_income, bre_passive_income, \
              corporate_tax_entity_confirmed, aggregation_complete, \
              passive_income_classification_complete, period_start, period_end, \
              group_status, assessed_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)",
        )
        .bind(engagement_id)
        .bind(assessment.rule_version)
        .bind(bre_status_name(assessment.status))
        .bind(Json(assessment.reasons.clone()))
        .bind(Json(assessment.missing_fields.clone()))
        .bind(assessment.passive_ratio.map(|value| value.to_string()))
        .bind(input.aggregated_turnover.map(|value| value.to_string()))
        .bind(input.assessable_income.map(|value| value.to_string()))
        .bind(input.bre_passive_income.map(|value| value.to_string()))
        .bind(input.corporate_tax_entity_confirmed)
        .bind(input.aggregation_complete)
        .bind(input.passive_income_classification_complete)
        .bind(input.period.start)
        .bind(input.period.end)
        .bind(group_status_name(input.group_status))
        .bind(actor)
        .execute(&mut *transaction)
        .await?;

        insert_audit(
            &mut transaction,
            engagement_id,
            actor,
            "bre.assessed",
            json!({"rule_version": assessment.rule_version, "status": bre_status_name(assessment.status)}),
        )
        .await?;
        let workspace = load_workspace_in_transaction(&mut transaction, engagement_id).await?;
        transaction.commit().await?;
        Ok(workspace)
    }

    async fn begin_write(
        &self,
        session_id: Uuid,
        engagement_id: Uuid,
    ) -> Result<(Transaction<'static, Postgres>, Uuid, EngagementRow), EngagementRepositoryError>
    {
        let (transaction, actor, engagement, _) = self
            .begin_write_with_acceptance(session_id, engagement_id)
            .await?;
        Ok((transaction, actor, engagement))
    }

    async fn begin_write_with_acceptance(
        &self,
        session_id: Uuid,
        engagement_id: Uuid,
    ) -> Result<
        (Transaction<'static, Postgres>, Uuid, EngagementRow, bool),
        EngagementRepositoryError,
    > {
        let mut transaction = SessionContext::new(session_id).begin(&self.pool).await?;
        let actor = current_user(&mut transaction).await?;
        // Authorize before requesting a row write lock. PostgreSQL otherwise
        // returns a low-level locking error to read-only viewers instead of the
        // repository's consistent authorization error.
        fetch_engagement(&mut transaction, engagement_id, false).await?;
        let (can_write, can_accept): (bool, bool) = sqlx::query_as(
            "SELECT public.app_can_write_engagement($1), public.app_can_accept_management($1)",
        )
        .bind(engagement_id)
        .fetch_one(&mut *transaction)
        .await?;
        if !can_write {
            return Err(EngagementRepositoryError::AccessDenied);
        }
        // Every mutation re-reads the revision under the same engagement lock,
        // serializing imports, disposition batches, and dependency checks.
        let engagement = fetch_engagement(&mut transaction, engagement_id, true).await?;
        Ok((transaction, actor, engagement, can_accept))
    }
}

#[derive(Debug, FromRow)]
struct EngagementRow {
    trial_balance_revision: i64,
    entity_kind: String,
    group_status: String,
    period_start: NaiveDate,
    period_end: NaiveDate,
    currency: String,
}

impl EngagementRow {
    fn revision(&self) -> Result<u64, EngagementRepositoryError> {
        nonnegative_revision(self.trial_balance_revision)
    }
}

#[derive(Debug, FromRow)]
struct RevisionRow {
    id: Uuid,
    revision: i64,
    source_csv: String,
    gst_basis: String,
}

#[derive(Debug, FromRow)]
struct DispositionRow {
    account_code: String,
    status: String,
    canonical_account: Option<String>,
    exclusion_reason: Option<String>,
}

#[derive(Debug, FromRow)]
struct GroupRow {
    id: Uuid,
    key: String,
    dependency_key: String,
    dependency_revision: i64,
    accepted_revision: Option<i64>,
    management_accepted: bool,
    review_state: String,
}

#[derive(Debug, FromRow)]
struct ComponentRow {
    group_id: Uuid,
    key: String,
    kind: String,
    amount: String,
    direction: String,
    classification: String,
    origin: String,
    calculation_status: String,
    evidence_reference: Option<String>,
    disposal_type: Option<String>,
}

#[derive(Debug, FromRow)]
struct BreRow {
    rule_version: String,
    status: String,
    reasons: Json<Vec<String>>,
    missing_fields: Json<Vec<String>>,
    passive_ratio: Option<String>,
    period_start: NaiveDate,
    period_end: NaiveDate,
    group_status: String,
}

struct LoadedBreAssessment {
    assessment: BreAssessment,
    period: IncomePeriod,
    group_status: GroupStatus,
}

struct LoadedTrialBalance {
    revision_id: Uuid,
    #[allow(dead_code)]
    revision: u64,
    trial_balance: TrialBalance,
}

async fn current_user(
    transaction: &mut Transaction<'static, Postgres>,
) -> Result<Uuid, EngagementRepositoryError> {
    let user: Option<Uuid> = sqlx::query_scalar("SELECT public.app_current_user_id()")
        .fetch_one(&mut **transaction)
        .await?;
    user.ok_or(EngagementRepositoryError::AccessDenied)
}

async fn fetch_engagement(
    transaction: &mut Transaction<'static, Postgres>,
    engagement_id: Uuid,
    for_update: bool,
) -> Result<EngagementRow, EngagementRepositoryError> {
    const COLUMNS: &str = "trial_balance_revision, entity_kind, group_status, \
                           period_start, period_end, currency";
    let sql = if for_update {
        format!("SELECT {COLUMNS} FROM public.engagements WHERE id = $1 FOR UPDATE")
    } else {
        format!("SELECT {COLUMNS} FROM public.engagements WHERE id = $1")
    };
    sqlx::query_as::<_, EngagementRow>(&sql)
        .bind(engagement_id)
        .fetch_optional(&mut **transaction)
        .await?
        .ok_or(EngagementRepositoryError::EngagementNotFound)
}

async fn load_workspace_in_transaction(
    transaction: &mut Transaction<'static, Postgres>,
    engagement_id: Uuid,
) -> Result<DemoEngagement, EngagementRepositoryError> {
    let engagement = fetch_engagement(transaction, engagement_id, false).await?;
    let scope = scope_from_row(&engagement)?;
    let revision = engagement.revision()?;
    let loaded_trial_balance = load_trial_balance(transaction, engagement_id).await?;
    let trial_balance = match (revision, loaded_trial_balance) {
        (0, None) => None,
        (expected, Some(loaded)) if expected == loaded.revision => Some(loaded.trial_balance),
        (expected, actual) => {
            return Err(EngagementRepositoryError::InconsistentState(format!(
                "engagement revision {expected} does not match latest source revision {:?}",
                actual.map(|loaded| loaded.revision)
            )));
        }
    };
    let groups = load_groups(transaction, engagement_id).await?;
    let (bre_assessment, bre_period, bre_group_status) =
        match load_bre(transaction, engagement_id).await? {
            Some(loaded) => (loaded.assessment, loaded.period, loaded.group_status),
            None => {
                let input = default_bre_input(scope);
                (evaluate(&input)?, input.period, input.group_status)
            }
        };
    Ok(DemoEngagement {
        scope,
        trial_balance,
        trial_balance_revision: revision,
        groups,
        bre_period,
        bre_group_status,
        bre_assessment,
    })
}

async fn load_trial_balance(
    transaction: &mut Transaction<'static, Postgres>,
    engagement_id: Uuid,
) -> Result<Option<LoadedTrialBalance>, EngagementRepositoryError> {
    let Some(revision) = sqlx::query_as::<_, RevisionRow>(
        "SELECT id, revision, source_csv, gst_basis FROM public.trial_balance_revisions \
         WHERE engagement_id = $1 ORDER BY revision DESC LIMIT 1",
    )
    .bind(engagement_id)
    .fetch_optional(&mut **transaction)
    .await?
    else {
        return Ok(None);
    };
    let gst_basis = parse_gst_basis(&revision.gst_basis)?;
    let mut trial_balance = TrialBalance::from_csv(&revision.source_csv, gst_basis)?;
    let dispositions = sqlx::query_as::<_, DispositionRow>(
        "SELECT account_code, status, canonical_account, exclusion_reason \
         FROM public.trial_balance_dispositions WHERE revision_id = $1 ORDER BY account_code",
    )
    .bind(revision.id)
    .fetch_all(&mut **transaction)
    .await?;
    for row in dispositions {
        let disposition = domain_disposition(&row)?;
        trial_balance.set_disposition(&row.account_code, disposition)?;
    }
    Ok(Some(LoadedTrialBalance {
        revision_id: revision.id,
        revision: nonnegative_revision(revision.revision)?,
        trial_balance,
    }))
}

async fn load_groups(
    transaction: &mut Transaction<'static, Postgres>,
    engagement_id: Uuid,
) -> Result<Vec<StoredAdjustmentGroup>, EngagementRepositoryError> {
    let group_rows = sqlx::query_as::<_, GroupRow>(
        "SELECT id, key, dependency_key, dependency_revision, accepted_revision, \
                management_accepted, review_state \
         FROM public.adjustment_groups WHERE engagement_id = $1 \
         ORDER BY created_at, key, id",
    )
    .bind(engagement_id)
    .fetch_all(&mut **transaction)
    .await?;
    let component_rows = sqlx::query_as::<_, ComponentRow>(
        "SELECT c.group_id, c.key, c.kind, c.amount, c.direction, c.classification, c.origin, \
                c.calculation_status, c.evidence_reference, c.disposal_type \
         FROM public.adjustment_components AS c \
         JOIN public.adjustment_groups AS g ON g.id = c.group_id \
         WHERE g.engagement_id = $1 ORDER BY c.group_id, c.position",
    )
    .bind(engagement_id)
    .fetch_all(&mut **transaction)
    .await?;
    let mut components_by_group: HashMap<Uuid, Vec<ComponentRow>> = HashMap::new();
    for component in component_rows {
        components_by_group
            .entry(component.group_id)
            .or_default()
            .push(component);
    }

    let mut stored_groups = Vec::with_capacity(group_rows.len());
    for row in group_rows {
        let current_dependency = DependencyRevision::new(
            row.dependency_key.clone(),
            nonnegative_revision(row.dependency_revision)?,
        );
        let components = components_by_group
            .remove(&row.id)
            .unwrap_or_default()
            .into_iter()
            .map(domain_component)
            .collect::<Result<Vec<_>, _>>()?;
        let accepted_revision = row
            .accepted_revision
            .map(nonnegative_revision)
            .transpose()?;
        let initial_dependency = if row.management_accepted {
            let accepted = accepted_revision.ok_or_else(|| {
                EngagementRepositoryError::InconsistentState(format!(
                    "accepted group {} has no accepted revision",
                    row.key
                ))
            })?;
            DependencyRevision::new(row.dependency_key.clone(), accepted)
        } else {
            current_dependency.clone()
        };
        let mut group = AdjustmentGroup::new(&row.key, initial_dependency, components)?;
        if row.management_accepted {
            group.accept();
            group.apply_dependency_revision(current_dependency.clone());
        } else {
            match row.review_state.as_str() {
                "unreviewed" => {}
                "modified" => group.modify(),
                "rejected" => group.reject(),
                other => {
                    return Err(EngagementRepositoryError::InconsistentState(format!(
                        "group {} has non-management review state {other}",
                        row.key
                    )));
                }
            }
        }
        if review_state_name(group.review_state()) != row.review_state {
            return Err(EngagementRepositoryError::InconsistentState(format!(
                "group {} persisted review state {} does not match its dependency snapshots",
                row.key, row.review_state
            )));
        }
        stored_groups.push(StoredAdjustmentGroup {
            group,
            dependency: current_dependency,
        });
    }
    Ok(stored_groups)
}

async fn load_bre(
    transaction: &mut Transaction<'static, Postgres>,
    engagement_id: Uuid,
) -> Result<Option<LoadedBreAssessment>, EngagementRepositoryError> {
    let Some(row) = sqlx::query_as::<_, BreRow>(
        "SELECT rule_version, status, reasons, missing_fields, passive_ratio, \
         period_start, period_end, group_status \
         FROM public.bre_assessments WHERE engagement_id = $1 \
         ORDER BY assessed_at DESC, id DESC LIMIT 1",
    )
    .bind(engagement_id)
    .fetch_optional(&mut **transaction)
    .await?
    else {
        return Ok(None);
    };
    let period = IncomePeriod::new(row.period_start, row.period_end);
    let group_status = parse_group_status(&row.group_status)?;
    let status = parse_bre_status(&row.status)?;
    let registered_rule_pack = company_rule_pack(period);
    let rule_pack = registered_rule_pack.unwrap_or(&FY2025_26_RULE_PACK);
    if row.rule_version != rule_pack.bre_rule_version() {
        return Err(EngagementRepositoryError::InconsistentState(format!(
            "BRE rule version {} does not match assessment period {} to {}",
            row.rule_version, period.start, period.end
        )));
    }
    let scope_is_unsupported =
        registered_rule_pack.is_none() || group_status != GroupStatus::Standalone;
    if scope_is_unsupported != (status == BreStatus::Unsupported) {
        return Err(EngagementRepositoryError::InconsistentState(format!(
            "BRE status {status:?} does not match assessment scope {} to {} / {group_status:?}",
            period.start, period.end
        )));
    }
    let passive_ratio = row
        .passive_ratio
        .map(|value| parse_decimal(&value, "BRE passive ratio"))
        .transpose()?;
    Ok(Some(LoadedBreAssessment {
        assessment: BreAssessment {
            rule_version: rule_pack.bre_rule_version(),
            status,
            reasons: row.reasons.0,
            missing_fields: row.missing_fields.0,
            passive_ratio,
        },
        period,
        group_status,
    }))
}

async fn insert_audit(
    transaction: &mut Transaction<'static, Postgres>,
    engagement_id: Uuid,
    actor: Uuid,
    event_type: &str,
    payload: serde_json::Value,
) -> Result<(), EngagementRepositoryError> {
    sqlx::query(
        "INSERT INTO public.audit_events (engagement_id, actor_user_id, event_type, payload) \
         VALUES ($1, $2, $3, $4)",
    )
    .bind(engagement_id)
    .bind(actor)
    .bind(event_type)
    .bind(payload)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

fn scope_from_row(
    row: &EngagementRow,
) -> Result<tax_domain::scope::EngagementScopeInput, EngagementRepositoryError> {
    Ok(tax_domain::scope::EngagementScopeInput {
        entity_kind: match row.entity_kind.as_str() {
            "private_company" => EntityKind::PrivateCompany,
            "public_company" => EntityKind::PublicCompany,
            other => return Err(invalid_enum("entity kind", other)),
        },
        group_status: parse_group_status(&row.group_status)?,
        period: IncomePeriod::new(row.period_start, row.period_end),
        currency: match row.currency.as_str() {
            "AUD" => Currency::Aud,
            "USD" => Currency::Usd,
            _ => Currency::Other,
        },
    })
}

fn normalize_disposition(
    disposition: AccountDisposition,
) -> Result<AccountDisposition, DispositionError> {
    match disposition {
        AccountDisposition::Included {
            canonical_account_code,
        } => AccountDisposition::included(canonical_account_code),
        AccountDisposition::Excluded { reason } => AccountDisposition::excluded(reason),
        AccountDisposition::Unresolved => Ok(AccountDisposition::Unresolved),
    }
}

fn disposition_parts(
    disposition: &AccountDisposition,
) -> (&'static str, Option<&str>, Option<&str>) {
    match disposition {
        AccountDisposition::Included {
            canonical_account_code,
        } => ("included", Some(canonical_account_code), None),
        AccountDisposition::Excluded { reason } => ("excluded", None, Some(reason)),
        AccountDisposition::Unresolved => ("unresolved", None, None),
    }
}

fn domain_disposition(
    row: &DispositionRow,
) -> Result<AccountDisposition, EngagementRepositoryError> {
    Ok(match row.status.as_str() {
        "included" => {
            AccountDisposition::included(row.canonical_account.clone().unwrap_or_default())?
        }
        "excluded" => {
            AccountDisposition::excluded(row.exclusion_reason.clone().unwrap_or_default())?
        }
        "unresolved" => AccountDisposition::Unresolved,
        other => return Err(invalid_enum("disposition status", other)),
    })
}

fn domain_component(row: ComponentRow) -> Result<AdjustmentComponent, EngagementRepositoryError> {
    let kind = parse_adjustment_kind(&row.kind)?;
    let direction = match row.direction.as_str() {
        "add_back" => AdjustmentDirection::AddBack,
        "deduction" => AdjustmentDirection::Deduction,
        other => return Err(invalid_enum("adjustment direction", other)),
    };
    let classification = match row.classification.as_str() {
        "permanent" => DifferenceClassification::Permanent,
        "timing" => DifferenceClassification::Timing,
        "capital" => DifferenceClassification::Capital,
        "non_assessable" => DifferenceClassification::NonAssessable,
        other => return Err(invalid_enum("difference classification", other)),
    };
    let origin = match row.origin.as_str() {
        "manual" => ValueOrigin::Manual,
        "imported" => ValueOrigin::Imported,
        "ocr_assisted" => ValueOrigin::OcrAssisted,
        "ai_proposed" => ValueOrigin::AiProposed,
        "deterministic_calculation" => ValueOrigin::DeterministicCalculation,
        other => return Err(invalid_enum("value origin", other)),
    };
    let calculation_status = match row.calculation_status.as_str() {
        "system_calculated" => CalculationStatus::SystemCalculated,
        "manual_evidence_linked" => CalculationStatus::ManualEvidenceLinked,
        other => return Err(invalid_enum("calculation status", other)),
    };
    let provenance = ComponentProvenance::new(origin, calculation_status, row.evidence_reference)?;
    let amount = parse_decimal(&row.amount, "adjustment amount")?;
    if kind == AdjustmentKind::TaxableDisposalGainLoss {
        let disposal_type = match row.disposal_type.as_deref() {
            Some("capital") => TaxableDisposalType::Capital,
            Some("depreciating_asset_balancing") => TaxableDisposalType::DepreciatingAssetBalancing,
            Some("revenue_asset") => TaxableDisposalType::RevenueAsset,
            Some(other) => return Err(invalid_enum("taxable disposal type", other)),
            None => {
                return Err(EngagementRepositoryError::InconsistentState(
                    "taxable disposal has no disposal type".to_owned(),
                ));
            }
        };
        Ok(AdjustmentComponent::taxable_disposal(
            row.key,
            amount,
            direction,
            classification,
            disposal_type,
            provenance,
        )?)
    } else {
        Ok(AdjustmentComponent::new(
            row.key,
            kind,
            amount,
            direction,
            classification,
            provenance,
        )?)
    }
}

fn parse_decimal(input: &str, field: &str) -> Result<Decimal, EngagementRepositoryError> {
    Decimal::from_str(input).map_err(|error| {
        EngagementRepositoryError::InconsistentState(format!(
            "invalid {field} decimal `{input}`: {error}"
        ))
    })
}

fn nonnegative_revision(value: i64) -> Result<u64, EngagementRepositoryError> {
    u64::try_from(value).map_err(|_| {
        EngagementRepositoryError::InconsistentState(format!("negative persisted revision {value}"))
    })
}

fn revision_to_i64(value: u64) -> Result<i64, EngagementRepositoryError> {
    i64::try_from(value).map_err(|_| EngagementRepositoryError::RevisionOverflow)
}

fn invalid_enum(kind: &str, value: &str) -> EngagementRepositoryError {
    EngagementRepositoryError::InconsistentState(format!("unknown {kind} `{value}`"))
}

fn parse_gst_basis(value: &str) -> Result<GstBasis, EngagementRepositoryError> {
    match value {
        "exclusive" => Ok(GstBasis::Exclusive),
        "inclusive" => Ok(GstBasis::Inclusive),
        "outside" => Ok(GstBasis::Outside),
        "mixed" => Ok(GstBasis::Mixed),
        "unresolved" => Ok(GstBasis::Unresolved),
        other => Err(invalid_enum("GST basis", other)),
    }
}

fn gst_basis_name(value: GstBasis) -> &'static str {
    match value {
        GstBasis::Exclusive => "exclusive",
        GstBasis::Inclusive => "inclusive",
        GstBasis::Outside => "outside",
        GstBasis::Mixed => "mixed",
        GstBasis::Unresolved => "unresolved",
    }
}

fn parse_group_status(value: &str) -> Result<GroupStatus, EngagementRepositoryError> {
    match value {
        "standalone" => Ok(GroupStatus::Standalone),
        "tax_consolidated" => Ok(GroupStatus::TaxConsolidated),
        "consolidated" => Ok(GroupStatus::Consolidated),
        "global" => Ok(GroupStatus::Global),
        other => Err(invalid_enum("group status", other)),
    }
}

fn group_status_name(value: GroupStatus) -> &'static str {
    match value {
        GroupStatus::Standalone => "standalone",
        GroupStatus::TaxConsolidated => "tax_consolidated",
        GroupStatus::Consolidated => "consolidated",
        GroupStatus::Global => "global",
    }
}

fn parse_bre_status(value: &str) -> Result<BreStatus, EngagementRepositoryError> {
    match value {
        "eligible" => Ok(BreStatus::Eligible),
        "ineligible" => Ok(BreStatus::Ineligible),
        "insufficient_evidence" => Ok(BreStatus::InsufficientEvidence),
        "unsupported" => Ok(BreStatus::Unsupported),
        other => Err(invalid_enum("BRE status", other)),
    }
}

fn bre_status_name(value: BreStatus) -> &'static str {
    match value {
        BreStatus::Eligible => "eligible",
        BreStatus::Ineligible => "ineligible",
        BreStatus::InsufficientEvidence => "insufficient_evidence",
        BreStatus::Unsupported => "unsupported",
    }
}

fn review_state_name(value: ReviewState) -> &'static str {
    match value {
        ReviewState::Unreviewed => "unreviewed",
        ReviewState::Accepted => "accepted",
        ReviewState::Modified => "modified",
        ReviewState::Rejected => "rejected",
        ReviewState::Stale => "stale",
    }
}

fn parse_adjustment_kind(value: &str) -> Result<AdjustmentKind, EngagementRepositoryError> {
    match value {
        "accounting_depreciation" => Ok(AdjustmentKind::AccountingDepreciation),
        "tax_depreciation" => Ok(AdjustmentKind::TaxDepreciation),
        "fines_and_penalties" => Ok(AdjustmentKind::FinesAndPenalties),
        "entertainment" => Ok(AdjustmentKind::Entertainment),
        "leave_provisions" => Ok(AdjustmentKind::LeaveProvisions),
        "prepayments" => Ok(AdjustmentKind::Prepayments),
        "accounting_disposal_gain_loss" => Ok(AdjustmentKind::AccountingDisposalGainLoss),
        "taxable_disposal_gain_loss" => Ok(AdjustmentKind::TaxableDisposalGainLoss),
        "other_adjustment" => Ok(AdjustmentKind::OtherAdjustment),
        other => Err(invalid_enum("adjustment kind", other)),
    }
}

fn adjustment_kind_name(value: AdjustmentKind) -> &'static str {
    match value {
        AdjustmentKind::AccountingDepreciation => "accounting_depreciation",
        AdjustmentKind::TaxDepreciation => "tax_depreciation",
        AdjustmentKind::FinesAndPenalties => "fines_and_penalties",
        AdjustmentKind::Entertainment => "entertainment",
        AdjustmentKind::LeaveProvisions => "leave_provisions",
        AdjustmentKind::Prepayments => "prepayments",
        AdjustmentKind::AccountingDisposalGainLoss => "accounting_disposal_gain_loss",
        AdjustmentKind::TaxableDisposalGainLoss => "taxable_disposal_gain_loss",
        AdjustmentKind::OtherAdjustment => "other_adjustment",
    }
}

fn direction_name(value: AdjustmentDirection) -> &'static str {
    match value {
        AdjustmentDirection::AddBack => "add_back",
        AdjustmentDirection::Deduction => "deduction",
    }
}

fn classification_name(value: DifferenceClassification) -> &'static str {
    match value {
        DifferenceClassification::Permanent => "permanent",
        DifferenceClassification::Timing => "timing",
        DifferenceClassification::Capital => "capital",
        DifferenceClassification::NonAssessable => "non_assessable",
    }
}

fn origin_name(value: ValueOrigin) -> &'static str {
    match value {
        ValueOrigin::Manual => "manual",
        ValueOrigin::Imported => "imported",
        ValueOrigin::OcrAssisted => "ocr_assisted",
        ValueOrigin::AiProposed => "ai_proposed",
        ValueOrigin::DeterministicCalculation => "deterministic_calculation",
    }
}

fn calculation_status_name(value: CalculationStatus) -> &'static str {
    match value {
        CalculationStatus::SystemCalculated => "system_calculated",
        CalculationStatus::ManualEvidenceLinked => "manual_evidence_linked",
    }
}

fn disposal_type_name(value: TaxableDisposalType) -> &'static str {
    match value {
        TaxableDisposalType::Capital => "capital",
        TaxableDisposalType::DepreciatingAssetBalancing => "depreciating_asset_balancing",
        TaxableDisposalType::RevenueAsset => "revenue_asset",
    }
}
