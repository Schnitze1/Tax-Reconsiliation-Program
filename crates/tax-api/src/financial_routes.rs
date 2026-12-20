use axum::{
    Json, Router,
    extract::{Extension, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::json;
use tax_auth::ValidatedSession;
use tax_contracts::{
    AdjustmentGroupResponse, BreAssessmentRequest, BreAssessmentResponse,
    CreateAdjustmentGroupRequest, DispositionStatusDto, GroupStatusDto, ImportTrialBalanceRequest,
    ImportTrialBalanceResponse, LocalDevelopmentMetadata, ReconciliationResponse,
    UpdateDispositionsRequest, UpdateDispositionsResponse, WorkspaceResponse,
};
use tax_domain::{
    adjustment::{AdjustmentGroup, DependencyRevision},
    scope::GroupStatus,
    trial_balance::AccountDisposition,
};
use tax_persistence::{DemoEngagement, EngagementRepository, EngagementRepositoryError};
use uuid::Uuid;

use crate::{
    error::{ApiError, ApiJson},
    repository::default_bre_input,
    routes::{
        demo_response, domain_component, gst_basis, invalid_disposition, parse_date,
        reconciliation_response,
    },
    views::{adjustment_group_dto, bre_assessment_dto, trial_balance_dto},
};

#[derive(Clone)]
pub(crate) struct AuthenticatedEngagement {
    repository: EngagementRepository,
    engagement_id: Uuid,
}

impl AuthenticatedEngagement {
    pub(crate) fn new(repository: EngagementRepository, engagement_id: Uuid) -> Self {
        Self {
            repository,
            engagement_id,
        }
    }

    pub(crate) fn id(&self) -> Uuid {
        self.engagement_id
    }
}

pub(crate) fn engagement_router(engagement: AuthenticatedEngagement) -> Router {
    Router::new()
        .route("/api/engagements/demo", get(demo_engagement))
        .route("/api/engagements/demo/workspace", get(workspace))
        .route(
            "/api/engagements/demo/trial-balance/import",
            post(import_trial_balance),
        )
        .route(
            "/api/engagements/demo/trial-balance/dispositions",
            post(update_dispositions),
        )
        .route(
            "/api/engagements/demo/adjustment-groups",
            post(create_adjustment_group),
        )
        .route("/api/engagements/demo/bre-assessment", post(assess_bre))
        .route("/api/engagements/demo/reconciliation", get(reconciliation))
        .route(
            "/api/engagements/demo/working-paper.csv",
            get(working_paper_csv),
        )
        .with_state(engagement)
}

async fn demo_engagement(
    State(engagement): State<AuthenticatedEngagement>,
    Extension(session): Extension<ValidatedSession>,
) -> Result<Json<tax_contracts::DemoEngagementResponse>, ApiError> {
    let workspace = load(&engagement, &session).await?;
    Ok(Json(demo_response(
        &workspace,
        LocalDevelopmentMetadata::authenticated_postgresql(),
    )))
}

async fn workspace(
    State(engagement): State<AuthenticatedEngagement>,
    Extension(session): Extension<ValidatedSession>,
) -> Result<Json<WorkspaceResponse>, ApiError> {
    let workspace = load(&engagement, &session).await?;
    let reconciliation = if workspace.trial_balance.is_some() {
        Some(reconciliation_response(
            &workspace,
            LocalDevelopmentMetadata::authenticated_postgresql(),
        )?)
    } else {
        None
    };
    Ok(Json(WorkspaceResponse {
        local_development: LocalDevelopmentMetadata::authenticated_postgresql(),
        engagement: demo_response(
            &workspace,
            LocalDevelopmentMetadata::authenticated_postgresql(),
        ),
        reconciliation,
    }))
}

async fn import_trial_balance(
    State(engagement): State<AuthenticatedEngagement>,
    Extension(session): Extension<ValidatedSession>,
    ApiJson(request): ApiJson<ImportTrialBalanceRequest>,
) -> Result<Json<ImportTrialBalanceResponse>, ApiError> {
    let workspace = engagement
        .repository
        .import_trial_balance(
            session.session_id,
            engagement.engagement_id,
            &request.csv,
            gst_basis(request.gst_basis),
        )
        .await
        .map_err(map_repository_error)?;
    let trial_balance = workspace
        .trial_balance
        .as_ref()
        .ok_or_else(ApiError::internal)?;
    Ok(Json(ImportTrialBalanceResponse {
        local_development: LocalDevelopmentMetadata::authenticated_postgresql(),
        trial_balance_revision: workspace.trial_balance_revision,
        trial_balance: trial_balance_dto(workspace.trial_balance_revision, trial_balance),
    }))
}

async fn update_dispositions(
    State(engagement): State<AuthenticatedEngagement>,
    Extension(session): Extension<ValidatedSession>,
    ApiJson(request): ApiJson<UpdateDispositionsRequest>,
) -> Result<Json<UpdateDispositionsResponse>, ApiError> {
    let updates = request
        .updates
        .into_iter()
        .map(|update| {
            let account_code = update.account_code.trim().to_owned();
            let disposition = match update.status {
                DispositionStatusDto::Included => {
                    AccountDisposition::included(update.canonical_account_code.unwrap_or_default())
                }
                DispositionStatusDto::Excluded => {
                    AccountDisposition::excluded(update.reason.unwrap_or_default())
                }
                DispositionStatusDto::Unresolved => {
                    return Err(ApiError::unprocessable(
                        "invalid_disposition",
                        "An update must mark an account included or excluded, not unresolved.",
                        json!({"account_code": account_code}),
                    ));
                }
            }
            .map_err(|error| invalid_disposition(&account_code, error.to_string()))?;
            Ok((account_code, disposition))
        })
        .collect::<Result<Vec<_>, ApiError>>()?;
    let workspace = engagement
        .repository
        .update_dispositions(
            session.session_id,
            engagement.engagement_id,
            request.expected_trial_balance_revision,
            updates,
        )
        .await
        .map_err(map_repository_error)?;
    let trial_balance = workspace
        .trial_balance
        .as_ref()
        .ok_or_else(ApiError::internal)?;
    Ok(Json(UpdateDispositionsResponse {
        local_development: LocalDevelopmentMetadata::authenticated_postgresql(),
        trial_balance_revision: workspace.trial_balance_revision,
        trial_balance: trial_balance_dto(workspace.trial_balance_revision, trial_balance),
    }))
}

async fn create_adjustment_group(
    State(engagement): State<AuthenticatedEngagement>,
    Extension(session): Extension<ValidatedSession>,
    ApiJson(request): ApiJson<CreateAdjustmentGroupRequest>,
) -> Result<Json<AdjustmentGroupResponse>, ApiError> {
    let group_key = request.key.trim().to_owned();
    let dependency_key = request.dependency.key.trim().to_owned();
    let components = request
        .components
        .into_iter()
        .map(domain_component)
        .collect::<Result<Vec<_>, _>>()?;
    let dependency = DependencyRevision::new(dependency_key, request.dependency.revision);
    let group = AdjustmentGroup::new(&group_key, dependency, components).map_err(|error| {
        ApiError::unprocessable(
            "invalid_adjustment_group",
            "The adjustment group is invalid.",
            json!({"reason": error.to_string()}),
        )
    })?;
    let validation_errors = group.validation_errors();
    if !validation_errors.is_empty() {
        return Err(ApiError::unprocessable(
            "invalid_adjustment_group",
            "The adjustment group is incomplete or internally inconsistent.",
            json!({"reasons": validation_errors.iter().map(ToString::to_string).collect::<Vec<_>>() }),
        ));
    }
    let workspace = engagement
        .repository
        .create_adjustment_group(
            session.session_id,
            engagement.engagement_id,
            group,
            request.management_accepted,
        )
        .await
        .map_err(map_repository_error)?;
    let stored = workspace
        .groups
        .iter()
        .find(|stored| stored.group.key() == group_key)
        .ok_or_else(ApiError::internal)?;
    Ok(Json(AdjustmentGroupResponse {
        local_development: LocalDevelopmentMetadata::authenticated_postgresql(),
        group: adjustment_group_dto(stored),
    }))
}

async fn assess_bre(
    State(engagement): State<AuthenticatedEngagement>,
    Extension(session): Extension<ValidatedSession>,
    ApiJson(request): ApiJson<BreAssessmentRequest>,
) -> Result<Json<BreAssessmentResponse>, ApiError> {
    let current = load(&engagement, &session).await?;
    let mut input = default_bre_input(current.scope);
    input.aggregated_turnover = request.aggregated_turnover.map(|amount| amount.amount());
    input.assessable_income = request.assessable_income.map(|amount| amount.amount());
    input.bre_passive_income = request.bre_passive_income.map(|amount| amount.amount());
    input.corporate_tax_entity_confirmed = request.corporate_tax_entity_confirmed;
    input.aggregation_complete = request.aggregation_complete;
    input.passive_income_classification_complete = request.passive_income_classification_complete;
    if let Some(period) = request.period {
        input.period.start = parse_date(&period.start, "period.start")?;
        input.period.end = parse_date(&period.end, "period.end")?;
    }
    if let Some(group_status) = request.group_status {
        input.group_status = match group_status {
            GroupStatusDto::Standalone => GroupStatus::Standalone,
            GroupStatusDto::TaxConsolidated => GroupStatus::TaxConsolidated,
            GroupStatusDto::Consolidated => GroupStatus::Consolidated,
            GroupStatusDto::Global => GroupStatus::Global,
        };
    }
    let workspace = engagement
        .repository
        .assess_bre(session.session_id, engagement.engagement_id, input)
        .await
        .map_err(map_repository_error)?;
    Ok(Json(BreAssessmentResponse {
        local_development: LocalDevelopmentMetadata::authenticated_postgresql(),
        assessment: bre_assessment_dto(&workspace.bre_assessment),
    }))
}

async fn reconciliation(
    State(engagement): State<AuthenticatedEngagement>,
    Extension(session): Extension<ValidatedSession>,
) -> Result<Json<ReconciliationResponse>, ApiError> {
    let workspace = load(&engagement, &session).await?;
    Ok(Json(reconciliation_response(
        &workspace,
        LocalDevelopmentMetadata::authenticated_postgresql(),
    )?))
}

async fn working_paper_csv(
    State(engagement): State<AuthenticatedEngagement>,
    Extension(session): Extension<ValidatedSession>,
) -> Result<Response, ApiError> {
    let workspace = load(&engagement, &session).await?;
    let reconciliation = reconciliation_response(
        &workspace,
        LocalDevelopmentMetadata::authenticated_postgresql(),
    )?;
    let csv = crate::working_paper::generate(&workspace, &reconciliation)?;
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"demo-working-paper.csv\"",
            ),
        ],
        csv,
    )
        .into_response())
}

async fn load(
    engagement: &AuthenticatedEngagement,
    session: &ValidatedSession,
) -> Result<DemoEngagement, ApiError> {
    engagement
        .repository
        .load_workspace(session.session_id, engagement.engagement_id)
        .await
        .map_err(map_repository_error)
}

fn map_repository_error(error: EngagementRepositoryError) -> ApiError {
    match error {
        EngagementRepositoryError::EngagementNotFound => ApiError::with_status(
            StatusCode::NOT_FOUND,
            "engagement_not_found",
            "The engagement was not found.",
        ),
        EngagementRepositoryError::AccessDenied => ApiError::with_status(
            StatusCode::FORBIDDEN,
            "engagement_access_denied",
            "You do not have permission to modify this engagement.",
        ),
        EngagementRepositoryError::ManagementAcceptanceDenied => ApiError::with_status(
            StatusCode::FORBIDDEN,
            "management_acceptance_denied",
            "Management acceptance requires a client organisation admin or preparer.",
        ),
        EngagementRepositoryError::RevisionConflict { actual: 0, .. } => {
            ApiError::missing_trial_balance()
        }
        EngagementRepositoryError::RevisionConflict { expected, actual } => {
            ApiError::stale_trial_balance_revision(expected, actual)
        }
        EngagementRepositoryError::EmptyDispositionBatch => ApiError::unprocessable(
            "invalid_disposition",
            "At least one account disposition update is required.",
            json!({"field": "updates"}),
        ),
        EngagementRepositoryError::BlankDispositionAccount => ApiError::unprocessable(
            "invalid_disposition",
            "The account disposition is invalid.",
            json!({"reason": "account code must not be blank"}),
        ),
        EngagementRepositoryError::DuplicateDispositionAccount(account_code) => {
            ApiError::unprocessable(
                "duplicate_disposition_account_code",
                "Each account code may appear only once in a disposition batch.",
                json!({"account_code": account_code}),
            )
        }
        EngagementRepositoryError::DuplicateAdjustmentGroup(group_key) => ApiError::unprocessable(
            "duplicate_adjustment_group",
            "An adjustment group with this key already exists.",
            json!({"group_key": group_key}),
        ),
        EngagementRepositoryError::BlankDependencyKey => ApiError::unprocessable(
            "invalid_adjustment_group",
            "The dependency key must not be blank.",
            json!({"field": "dependency.key"}),
        ),
        EngagementRepositoryError::DependencyRevisionMismatch { provided, current } => {
            ApiError::unprocessable(
                "dependency_revision_mismatch",
                "The trial-balance dependency revision must match the current imported revision.",
                json!({
                    "dependency_key": "trial-balance",
                    "provided_revision": provided,
                    "current_revision": current
                }),
            )
        }
        EngagementRepositoryError::InvalidAdjustmentGroup(reasons) => ApiError::unprocessable(
            "invalid_adjustment_group",
            "The adjustment group is incomplete or internally inconsistent.",
            json!({"reasons": reasons}),
        ),
        EngagementRepositoryError::TrialBalanceImport(error) => ApiError::unprocessable(
            "trial_balance_import_failed",
            "The trial balance could not be imported.",
            json!({"reason": error.to_string()}),
        ),
        EngagementRepositoryError::Disposition(error) => ApiError::unprocessable(
            "invalid_disposition",
            "The account disposition is invalid.",
            json!({"reason": error.to_string()}),
        ),
        EngagementRepositoryError::Adjustment(error) => ApiError::unprocessable(
            "invalid_adjustment_group",
            "The adjustment group is invalid.",
            json!({"reason": error.to_string()}),
        ),
        EngagementRepositoryError::Bre(error) => ApiError::unprocessable(
            "invalid_bre_input",
            "The statutory BRE inputs are invalid.",
            json!({"reason": error.to_string()}),
        ),
        EngagementRepositoryError::RevisionOverflow
        | EngagementRepositoryError::InconsistentState(_)
        | EngagementRepositoryError::Database(_) => ApiError::internal(),
    }
}
