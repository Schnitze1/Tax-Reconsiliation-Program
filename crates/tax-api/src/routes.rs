use crate::{
    error::{ApiError, ApiJson},
    repository::{
        DemoEngagement, SharedDemoEngagement, StoredAdjustmentGroup, TRIAL_BALANCE_DEPENDENCY_KEY,
        default_bre_input,
    },
    views::{
        adjustment_group_dto, bre_assessment_dto, difference_summary_dto,
        prima_facie_comparison_dto, reconciliation_validation_error_dto, trial_balance_dto,
    },
};
use axum::{
    Json, Router,
    extract::State,
    http::{HeaderValue, Method, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::NaiveDate;
use serde_json::json;
use std::collections::HashSet;
use tax_contracts::{
    AdjustmentComponentDto, AdjustmentDirectionDto, AdjustmentGroupResponse, AdjustmentKindDto,
    BreAssessmentRequest, BreAssessmentResponse, CalculationStatusDto,
    CreateAdjustmentGroupRequest, DemoEngagementResponse, DifferenceClassificationDto,
    DispositionStatusDto, GroupStatusDto, GstBasisDto, HealthResponse, ImportTrialBalanceRequest,
    ImportTrialBalanceResponse, LocalDevelopmentMetadata, PeriodDto, ReconciliationResponse,
    ScopeDto, TaxableDisposalTypeDto, UpdateDispositionsRequest, UpdateDispositionsResponse,
    ValueOriginDto, WorkspaceResponse,
};
use tax_domain::{
    adjustment::{
        AdjustmentComponent, AdjustmentDirection, AdjustmentGroup, AdjustmentKind,
        CalculationStatus, ComponentProvenance, DependencyRevision, DifferenceClassification,
        TaxableDisposalType, ValueOrigin,
    },
    bre::{BreAssessment, BreInput, BreStatus, evaluate},
    company_rules::company_rule_pack,
    prima_facie::PrimaFacieComparison,
    reconciliation::{Reconciliation, ReconciliationError},
    scope::{EngagementScopeInput, GroupStatus},
    trial_balance::{AccountDisposition, GstBasis, TrialBalance},
};
use tower_http::cors::CorsLayer;

pub fn app(state: SharedDemoEngagement) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route(
            "/api/engagements/demo/tech-demo/vera-valenta",
            post(reset_vera_valenta_tech_demo),
        )
        .with_state(state.clone())
        .merge(engagement_router(state))
        .layer(
            CorsLayer::new()
                .allow_origin([
                    HeaderValue::from_static("http://localhost:5173"),
                    HeaderValue::from_static("http://127.0.0.1:5173"),
                    HeaderValue::from_static("http://localhost:5174"),
                    HeaderValue::from_static("http://127.0.0.1:5174"),
                ])
                .allow_methods([Method::GET, Method::POST, Method::OPTIONS])
                .allow_headers([header::CONTENT_TYPE])
                .allow_credentials(true),
        )
}

pub(crate) fn engagement_router(state: SharedDemoEngagement) -> Router {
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
        .with_state(state)
}

pub(crate) async fn health() -> Json<HealthResponse> {
    Json(HealthResponse::local_development())
}

async fn demo_engagement(
    State(state): State<SharedDemoEngagement>,
) -> Json<DemoEngagementResponse> {
    let engagement = state.read().await;
    Json(demo_response(&engagement, LocalDevelopmentMetadata::demo()))
}

async fn reset_vera_valenta_tech_demo(
    State(state): State<SharedDemoEngagement>,
    ApiJson(request): ApiJson<serde_json::Value>,
) -> Result<Json<DemoEngagementResponse>, ApiError> {
    if request != json!({}) {
        return Err(ApiError::unprocessable(
            "invalid_demo_reset",
            "The demo reset request must be an empty JSON object.",
            json!({}),
        ));
    }
    let demo = crate::demo_case::vera_valenta()?;
    let mut engagement = state.write().await;
    *engagement = demo;
    Ok(Json(demo_response(
        &engagement,
        LocalDevelopmentMetadata::demo(),
    )))
}

async fn workspace(
    State(state): State<SharedDemoEngagement>,
) -> Result<Json<WorkspaceResponse>, ApiError> {
    let engagement = state.read().await;
    let reconciliation = if engagement.trial_balance.is_some() {
        Some(reconciliation_response(
            &engagement,
            LocalDevelopmentMetadata::demo(),
        )?)
    } else {
        None
    };
    Ok(Json(WorkspaceResponse {
        local_development: LocalDevelopmentMetadata::demo(),
        engagement: demo_response(&engagement, LocalDevelopmentMetadata::demo()),
        reconciliation,
    }))
}

async fn import_trial_balance(
    State(state): State<SharedDemoEngagement>,
    ApiJson(request): ApiJson<ImportTrialBalanceRequest>,
) -> Result<Json<ImportTrialBalanceResponse>, ApiError> {
    let imported =
        TrialBalance::from_csv(&request.csv, gst_basis(request.gst_basis)).map_err(|error| {
            ApiError::unprocessable(
                "trial_balance_import_failed",
                "The trial balance could not be imported.",
                json!({"reason": error.to_string()}),
            )
        })?;

    let mut engagement = state.write().await;
    let mut draft = engagement.clone();
    let revision = draft
        .trial_balance_revision
        .checked_add(1)
        .ok_or_else(ApiError::internal)?;
    draft.trial_balance_revision = revision;
    draft.trial_balance = Some(imported);
    for stored in &mut draft.groups {
        let dependency = DependencyRevision::new(TRIAL_BALANCE_DEPENDENCY_KEY, revision);
        if stored.group.apply_dependency_revision(dependency.clone()) {
            stored.dependency = dependency;
        }
    }

    let response = ImportTrialBalanceResponse {
        local_development: LocalDevelopmentMetadata::demo(),
        trial_balance_revision: revision,
        trial_balance: trial_balance_dto(
            revision,
            draft.trial_balance.as_ref().expect("committed import"),
        ),
    };
    *engagement = draft;
    Ok(Json(response))
}

async fn update_dispositions(
    State(state): State<SharedDemoEngagement>,
    ApiJson(request): ApiJson<UpdateDispositionsRequest>,
) -> Result<Json<UpdateDispositionsResponse>, ApiError> {
    let mut engagement = state.write().await;
    let mut draft = engagement.clone();
    if draft.trial_balance.is_none() {
        return Err(ApiError::missing_trial_balance());
    }
    if draft.trial_balance_revision != request.expected_trial_balance_revision {
        return Err(ApiError::stale_trial_balance_revision(
            request.expected_trial_balance_revision,
            draft.trial_balance_revision,
        ));
    }
    if request.updates.is_empty() {
        return Err(ApiError::unprocessable(
            "invalid_disposition",
            "At least one account disposition update is required.",
            json!({"field": "updates"}),
        ));
    }

    let mut account_codes = HashSet::new();
    let updates = request
        .updates
        .into_iter()
        .map(|mut update| {
            update.account_code = update.account_code.trim().to_owned();
            if update.account_code.is_empty() {
                return Err(invalid_disposition(
                    &update.account_code,
                    "account code must not be blank".to_owned(),
                ));
            }
            if !account_codes.insert(update.account_code.clone()) {
                return Err(ApiError::unprocessable(
                    "duplicate_disposition_account_code",
                    "Each account code may appear only once in a disposition batch.",
                    json!({"account_code": update.account_code}),
                ));
            }
            Ok(update)
        })
        .collect::<Result<Vec<_>, ApiError>>()?;

    for update in updates {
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
                    json!({"account_code": update.account_code}),
                ));
            }
        }
        .map_err(|error| invalid_disposition(&update.account_code, error.to_string()))?;

        draft
            .trial_balance
            .as_mut()
            .expect("trial balance checked above")
            .set_disposition(&update.account_code, disposition)
            .map_err(|error| invalid_disposition(&update.account_code, error.to_string()))?;
    }

    let response = UpdateDispositionsResponse {
        local_development: LocalDevelopmentMetadata::demo(),
        trial_balance_revision: draft.trial_balance_revision,
        trial_balance: trial_balance_dto(
            draft.trial_balance_revision,
            draft
                .trial_balance
                .as_ref()
                .expect("trial balance checked above"),
        ),
    };
    *engagement = draft;
    Ok(Json(response))
}

async fn create_adjustment_group(
    State(state): State<SharedDemoEngagement>,
    ApiJson(request): ApiJson<CreateAdjustmentGroupRequest>,
) -> Result<Json<AdjustmentGroupResponse>, ApiError> {
    let mut engagement = state.write().await;
    let mut draft = engagement.clone();
    if draft
        .groups
        .iter()
        .any(|stored| stored.group.key() == request.key.trim())
    {
        return Err(ApiError::unprocessable(
            "duplicate_adjustment_group",
            "An adjustment group with this key already exists.",
            json!({"group_key": request.key}),
        ));
    }
    let dependency_key = request.dependency.key.trim().to_owned();
    if dependency_key.is_empty() {
        return Err(ApiError::unprocessable(
            "invalid_adjustment_group",
            "The dependency key must not be blank.",
            json!({"field": "dependency.key"}),
        ));
    }
    if dependency_key == TRIAL_BALANCE_DEPENDENCY_KEY
        && request.dependency.revision != draft.trial_balance_revision
    {
        return Err(ApiError::unprocessable(
            "dependency_revision_mismatch",
            "The trial-balance dependency revision must match the current imported revision.",
            json!({
                "dependency_key": dependency_key,
                "provided_revision": request.dependency.revision,
                "current_revision": draft.trial_balance_revision
            }),
        ));
    }

    let components = request
        .components
        .into_iter()
        .map(domain_component)
        .collect::<Result<Vec<_>, _>>()?;
    let dependency = DependencyRevision::new(dependency_key, request.dependency.revision);
    let mut group =
        AdjustmentGroup::new(request.key, dependency.clone(), components).map_err(|error| {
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
            json!({"reasons": validation_errors.iter().map(ToString::to_string).collect::<Vec<_>>()}),
        ));
    }
    if request.management_accepted {
        group.accept();
    }

    let stored = StoredAdjustmentGroup { group, dependency };
    let response = AdjustmentGroupResponse {
        local_development: LocalDevelopmentMetadata::demo(),
        group: adjustment_group_dto(&stored),
    };
    draft.groups.push(stored);
    *engagement = draft;
    Ok(Json(response))
}

fn commit_bre_assessment(
    engagement: &mut DemoEngagement,
    expected_scope: EngagementScopeInput,
    input: BreInput,
    assessment: BreAssessment,
) -> Result<(), ApiError> {
    if engagement.scope != expected_scope {
        return Err(ApiError::with_status(
            axum::http::StatusCode::CONFLICT,
            "engagement_scope_changed",
            "The engagement changed while BRE was being assessed. Retry against the current engagement.",
        ));
    }
    engagement.bre_period = input.period;
    engagement.bre_group_status = input.group_status;
    engagement.bre_assessment = assessment;
    Ok(())
}

async fn assess_bre(
    State(state): State<SharedDemoEngagement>,
    ApiJson(request): ApiJson<BreAssessmentRequest>,
) -> Result<Json<BreAssessmentResponse>, ApiError> {
    let engagement = state.read().await;
    let expected_scope = engagement.scope;
    let mut input = default_bre_input(expected_scope);
    drop(engagement);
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

    let assessment = evaluate(&input).map_err(|error| {
        ApiError::unprocessable(
            "invalid_bre_input",
            "The statutory BRE inputs are invalid.",
            json!({"reason": error.to_string()}),
        )
    })?;
    let response = BreAssessmentResponse {
        local_development: LocalDevelopmentMetadata::demo(),
        assessment: bre_assessment_dto(&assessment),
    };

    let mut engagement = state.write().await;
    commit_bre_assessment(&mut engagement, expected_scope, input, assessment)?;
    Ok(Json(response))
}

async fn reconciliation(
    State(state): State<SharedDemoEngagement>,
) -> Result<Json<ReconciliationResponse>, ApiError> {
    let engagement = state.read().await;
    Ok(Json(reconciliation_response(
        &engagement,
        LocalDevelopmentMetadata::demo(),
    )?))
}

async fn working_paper_csv(
    State(state): State<SharedDemoEngagement>,
) -> Result<Response, ApiError> {
    let engagement = state.read().await;
    let reconciliation = reconciliation_response(&engagement, LocalDevelopmentMetadata::demo())?;
    let csv = crate::working_paper::generate(&engagement, &reconciliation)?;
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

pub(crate) fn reconciliation_response(
    engagement: &DemoEngagement,
    local_development: LocalDevelopmentMetadata,
) -> Result<ReconciliationResponse, ApiError> {
    let Some(trial_balance) = engagement.trial_balance.as_ref() else {
        return Err(ApiError::missing_trial_balance());
    };
    let mut reconciliation =
        Reconciliation::from_trial_balance(trial_balance).map_err(|error| {
            ApiError::unprocessable(
                "reconciliation_calculation_failed",
                "The accounting totals cannot be calculated exactly.",
                json!({"reason": error.to_string()}),
            )
        })?;
    for stored in &engagement.groups {
        reconciliation
            .add_group(stored.group.clone())
            .map_err(|_| ApiError::internal())?;
    }
    let draft = reconciliation.draft().map_err(reconciliation_error)?;
    let validation_errors = draft
        .validation_errors()
        .iter()
        .map(reconciliation_validation_error_dto)
        .collect::<Vec<_>>();
    let approved = match reconciliation.approve() {
        Ok(approved) => Some(approved),
        Err(ReconciliationError::ApprovalBlocked(_)) => None,
        Err(error) => return Err(reconciliation_error(error)),
    };
    let difference_summary = approved
        .as_ref()
        .map(|approved| difference_summary_dto(approved.difference_summary()));
    let prima_facie_comparison = match (approved.as_ref(), engagement.bre_assessment.status) {
        (Some(approved), BreStatus::Eligible | BreStatus::Ineligible) => {
            let rule_pack =
                company_rule_pack(engagement.bre_period).ok_or_else(ApiError::internal)?;
            let comparison = PrimaFacieComparison::new_with_rule_pack(
                approved,
                &engagement.bre_assessment,
                rule_pack,
            )
            .map_err(|error| {
                ApiError::unprocessable(
                    "prima_facie_calculation_failed",
                    "The prima facie comparison cannot be calculated exactly.",
                    json!({"reason": error.to_string()}),
                )
            })?;
            Some(prima_facie_comparison_dto(&comparison))
        }
        _ => None,
    };

    Ok(ReconciliationResponse {
        local_development,
        trial_balance_revision: engagement.trial_balance_revision,
        accounting_profit: draft.accounting_profit().amount().into(),
        add_backs: draft.add_backs().amount().into(),
        deductions: draft.deductions().amount().into(),
        taxable_income_before_losses: draft.taxable_income_before_losses().amount().into(),
        difference_summary,
        validation_errors,
        bre_assessment: bre_assessment_dto(&engagement.bre_assessment),
        prima_facie_comparison,
    })
}

pub(crate) fn parse_date(input: &str, field: &str) -> Result<NaiveDate, ApiError> {
    NaiveDate::parse_from_str(input, "%Y-%m-%d").map_err(|_| {
        ApiError::unprocessable(
            "invalid_bre_input",
            "BRE period dates must use YYYY-MM-DD format.",
            json!({"field": field, "value": input}),
        )
    })
}

fn reconciliation_error(error: ReconciliationError) -> ApiError {
    ApiError::unprocessable(
        "reconciliation_calculation_failed",
        "The reconciliation cannot be calculated exactly.",
        json!({"reason": error.to_string()}),
    )
}

pub(crate) fn domain_component(
    input: AdjustmentComponentDto,
) -> Result<AdjustmentComponent, ApiError> {
    let origin = match input.origin {
        ValueOriginDto::Manual => ValueOrigin::Manual,
        ValueOriginDto::Imported => ValueOrigin::Imported,
        ValueOriginDto::OcrAssisted => ValueOrigin::OcrAssisted,
        ValueOriginDto::AiProposed => ValueOrigin::AiProposed,
        ValueOriginDto::DeterministicCalculation => ValueOrigin::DeterministicCalculation,
    };
    let calculation_status = match input.calculation_status {
        CalculationStatusDto::SystemCalculated => CalculationStatus::SystemCalculated,
        CalculationStatusDto::ManualEvidenceLinked => CalculationStatus::ManualEvidenceLinked,
    };
    let provenance = ComponentProvenance::new(origin, calculation_status, input.evidence_reference)
        .map_err(|error| {
            ApiError::unprocessable(
                "invalid_adjustment_provenance",
                "The adjustment origin, calculation status, and evidence are inconsistent.",
                json!({"component_key": input.key, "reason": error.to_string()}),
            )
        })?;
    let kind = match input.kind {
        AdjustmentKindDto::AccountingDepreciation => AdjustmentKind::AccountingDepreciation,
        AdjustmentKindDto::TaxDepreciation => AdjustmentKind::TaxDepreciation,
        AdjustmentKindDto::FinesAndPenalties => AdjustmentKind::FinesAndPenalties,
        AdjustmentKindDto::Entertainment => AdjustmentKind::Entertainment,
        AdjustmentKindDto::LeaveProvisions => AdjustmentKind::LeaveProvisions,
        AdjustmentKindDto::Prepayments => AdjustmentKind::Prepayments,
        AdjustmentKindDto::AccountingDisposalGainLoss => AdjustmentKind::AccountingDisposalGainLoss,
        AdjustmentKindDto::TaxableDisposalGainLoss => AdjustmentKind::TaxableDisposalGainLoss,
        AdjustmentKindDto::OtherAdjustment => AdjustmentKind::OtherAdjustment,
    };
    let direction = match input.direction {
        AdjustmentDirectionDto::AddBack => AdjustmentDirection::AddBack,
        AdjustmentDirectionDto::Deduction => AdjustmentDirection::Deduction,
    };
    let classification = match input.classification {
        DifferenceClassificationDto::Permanent => DifferenceClassification::Permanent,
        DifferenceClassificationDto::Timing => DifferenceClassification::Timing,
        DifferenceClassificationDto::Capital => DifferenceClassification::Capital,
        DifferenceClassificationDto::NonAssessable => DifferenceClassification::NonAssessable,
    };
    let amount = input.amount.amount();
    let result = match (kind, input.disposal_type) {
        (AdjustmentKind::TaxableDisposalGainLoss, Some(disposal_type)) => {
            let disposal_type = match disposal_type {
                TaxableDisposalTypeDto::Capital => TaxableDisposalType::Capital,
                TaxableDisposalTypeDto::DepreciatingAssetBalancing => {
                    TaxableDisposalType::DepreciatingAssetBalancing
                }
                TaxableDisposalTypeDto::RevenueAsset => TaxableDisposalType::RevenueAsset,
            };
            AdjustmentComponent::taxable_disposal(
                input.key,
                amount,
                direction,
                classification,
                disposal_type,
                provenance,
            )
        }
        (AdjustmentKind::TaxableDisposalGainLoss, None) => AdjustmentComponent::new(
            input.key,
            kind,
            amount,
            direction,
            classification,
            provenance,
        ),
        (_, Some(_)) => {
            return Err(ApiError::unprocessable(
                "invalid_adjustment_component",
                "A disposal type is valid only for a taxable disposal component.",
                json!({"component_key": input.key}),
            ));
        }
        (_, None) => AdjustmentComponent::new(
            input.key,
            kind,
            amount,
            direction,
            classification,
            provenance,
        ),
    };
    result.map_err(|error| {
        ApiError::unprocessable(
            "invalid_adjustment_component",
            "The adjustment component is invalid.",
            json!({"reason": error.to_string()}),
        )
    })
}

pub(crate) fn invalid_disposition(account_code: &str, reason: String) -> ApiError {
    ApiError::unprocessable(
        "invalid_disposition",
        "The account disposition is invalid.",
        json!({"account_code": account_code, "reason": reason}),
    )
}

pub(crate) fn gst_basis(gst_basis: GstBasisDto) -> GstBasis {
    match gst_basis {
        GstBasisDto::Exclusive => GstBasis::Exclusive,
        GstBasisDto::Inclusive => GstBasis::Inclusive,
        GstBasisDto::Outside => GstBasis::Outside,
        GstBasisDto::Mixed => GstBasis::Mixed,
        GstBasisDto::Unresolved => GstBasis::Unresolved,
    }
}

pub(crate) fn demo_response(
    engagement: &DemoEngagement,
    local_development: LocalDevelopmentMetadata,
) -> DemoEngagementResponse {
    DemoEngagementResponse {
        local_development,
        engagement_id: "demo".to_owned(),
        scope: ScopeDto {
            entity_kind: "private_company".to_owned(),
            group_status: "standalone".to_owned(),
            period: PeriodDto {
                start: engagement.scope.period.start.to_string(),
                end: engagement.scope.period.end.to_string(),
            },
            currency: "AUD".to_owned(),
        },
        trial_balance_revision: engagement.trial_balance_revision,
        trial_balance: engagement.trial_balance.as_ref().map(|trial_balance| {
            trial_balance_dto(engagement.trial_balance_revision, trial_balance)
        }),
        adjustment_groups: engagement.groups.iter().map(adjustment_group_dto).collect(),
        bre_assessment: bre_assessment_dto(&engagement.bre_assessment),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tax_domain::company_rules::FY2024_25_PERIOD;

    #[test]
    fn stale_bre_commit_cannot_overwrite_vera_reset() {
        let original = DemoEngagement::new();
        let expected_scope = original.scope;
        let input = default_bre_input(expected_scope);
        let assessment = evaluate(&input).expect("valid stale assessment");
        let mut reset = crate::demo_case::vera_valenta().expect("valid Vera reset");

        let result = commit_bre_assessment(&mut reset, expected_scope, input, assessment);

        assert!(result.is_err());
        assert_eq!(reset.bre_period, FY2024_25_PERIOD);
        assert_eq!(reset.bre_assessment.rule_version, "au-bre-2024-25-draft");
        assert_eq!(reset.scope.period, FY2024_25_PERIOD);
        assert_eq!(reset.trial_balance_revision, 1);
    }
}
