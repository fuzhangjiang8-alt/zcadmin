//! CRM 路由和 OpenAPI 注册。

#![allow(clippy::missing_docs_in_private_items)]

use super::*;
use kernel::prelude::*;

/// CRM 路由表，挂载到 `/api/crm`。
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/customers", get(api::list).post(api::create))
        .route(
            "/customers/{id}",
            get(api::get).patch(api::update).delete(api::delete),
        )
        .route("/opportunities/stats", get(api::opportunity_stats))
        .route(
            "/opportunities/stage-duration",
            get(api::opportunity_stage_duration),
        )
        .route(
            "/opportunities/stage-conversion",
            get(api::opportunity_stage_conversion),
        )
        .route("/opportunities/stuck", get(api::stuck_opportunities))
        .route(
            "/opportunities/{id}/contracts",
            get(api::opportunity_contracts),
        )
        .route(
            "/opportunities/{id}/stage-history",
            get(api::opportunity_stage_history),
        )
        .route("/dashboard/summary", get(api::dashboard_summary))
        .route("/dashboard/top-customers", get(api::top_customers))
        .route("/contracts/{id}/payments", get(api::contract_payments))
        .route("/customers/transfer", post(customer_transfer::transfer))
        .route("/customers/{id}/release", post(customer_transfer::release))
        .route("/customers/{id}/claim", post(customer_transfer::claim))
        .route("/customers/{id}/contracts", get(api::customer_contracts))
        .route("/customers/{id}/contacts", get(api::customer_contacts))
        .route(
            "/customers/{id}/activities",
            get(activity_read::customer_activities),
        )
        .route(
            "/customers/{id}/opportunities",
            get(api::customer_opportunities),
        )
        .merge(contact::router())
        .merge(activity::router())
        .merge(opportunity::router())
        .merge(contract::router())
        .merge(payment::router())
        .route("/customers/export", get(excel::export))
        .route("/customers/import", post(excel::import))
        .merge(sensitive::router())
}

/// OpenAPI 片段。
#[derive(utoipa::OpenApi)]
#[openapi(
    paths(
        api::list, api::create, api::get, api::update, api::delete,
        activity_read::customer_activities, activity::create, activity::complete, activity::remove,
        contact::list, contact::detail, contact::create, contact::update, contact::delete,
        opportunity::list, opportunity::detail, opportunity::create, opportunity::update, opportunity::delete,
        contract::list, contract::detail, contract::create, contract::update, contract::delete,
        payment::list, payment::detail, payment::create, payment::update, payment::delete,
        api::customer_contacts, api::customer_opportunities, api::customer_contracts,
        api::opportunity_contracts, api::opportunity_stage_history, api::opportunity_stage_duration,
        api::opportunity_stage_conversion, api::stuck_opportunities,
        api::opportunity_stats,
        api::contract_payments, api::dashboard_summary, api::top_customers,
        excel::export, excel::import,
        customer_transfer::transfer, customer_transfer::release, customer_transfer::claim,
        sensitive::backfill_handler
    ),
    components(schemas(
        sensitive::BackfillStats,
        activity_types::ActivityVo,
        activity_types::CreateActivityRequest,
        activity_types::CompleteActivityRequest,
        activity_types::ActivityQuery,
        model::CustomerVo,
        model::CustomerQuery,
        model::CreateCustomerRequest,
        model::UpdateCustomerRequest,
        excel::ImportResult,
        customer_transfer::TransferCustomersRequest,
        excel::ImportError,
        contact::ContactVo,
        contact::CreateContactRequest,
        contact::UpdateContactRequest,
        opportunity::OpportunityVo,
        opportunity::CreateOpportunityRequest,
        opportunity::UpdateOpportunityRequest,
        api::StageStat,
        contract::ContractVo,
        contract::CreateContractRequest,
        contract::UpdateContractRequest,
        payment::PaymentVo,
        payment::CreatePaymentRequest,
        payment::UpdatePaymentRequest,
        api::ContractPaymentsVo,
        api::DashboardSummary,
        api::MonthStat,
        api::TopCustomer,
        api::TopQuery,
        api::StageHistoryVo,
        api::StageDuration,
        api::StageConversion,
        api::StuckOpportunity,
        api::StuckQuery
    )),
    tags((name = "crm", description = "客户管理"))
)]
pub struct CrmApi;
