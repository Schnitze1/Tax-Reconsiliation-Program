use std::{
    env,
    io::{Error, ErrorKind},
    net::SocketAddr,
    sync::Arc,
};

use axum::Router;
use chrono::Duration;
use sqlx::PgPool;
use tax_api::{AuthServices, RagServices, app, authenticated_app, demo_state};
use tax_auth::{OidcConfig, OidcService, SessionService};
use tax_persistence::EngagementRepository;
use tax_rag::{provider::MistralRsEmbeddingProvider, repository::RagRepository};
use tokio::net::TcpListener;
use uuid::Uuid;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (router, mode) = router_from_environment().await?;
    let port = parse_api_port(env::var("TAX_API_PORT").ok().as_deref())?;
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let listener = TcpListener::bind(address).await?;
    println!("tax-api listening on http://{address} (AUTH_MODE={mode})");
    axum::serve(listener, router).await?;
    Ok(())
}

async fn router_from_environment() -> Result<(Router, &'static str), Box<dyn std::error::Error>> {
    match env::var("AUTH_MODE").as_deref() {
        Ok("local-development") => Ok((app(demo_state()), "local-development")),
        Ok("oidc") => Ok((oidc_router().await?, "oidc")),
        _ => Err(configuration_error(
            "AUTH_MODE must be 'oidc' or explicitly 'local-development'",
        )),
    }
}

async fn oidc_router() -> Result<Router, Box<dyn std::error::Error>> {
    let auth_database_url = required_environment("TAX_AUTH_DATABASE_URL")?;
    let engagement_database_url = required_environment("TAX_ENGAGEMENT_DATABASE_URL")?;
    let engagement_id = Uuid::parse_str(&required_environment("TAX_ENGAGEMENT_ID")?)
        .map_err(|_| configuration_error("TAX_ENGAGEMENT_ID must be a valid UUID"))?;
    let issuer_url = required_environment("TAX_OIDC_ISSUER_URL")?;
    let client_id = required_environment("TAX_OIDC_CLIENT_ID")?;
    let callback_url = required_environment("TAX_OIDC_REDIRECT_URL")?;
    let app_url = required_environment("TAX_APP_URL")?;
    let flow_seconds = positive_seconds("TAX_OIDC_FLOW_SECONDS")?;
    let absolute_seconds = positive_seconds("TAX_SESSION_ABSOLUTE_SECONDS")?;
    let idle_seconds = positive_seconds("TAX_SESSION_IDLE_SECONDS")?;
    let insecure_loopback_only = environment_flag("TAX_SESSION_COOKIE_INSECURE_LOOPBACK")?;

    let oidc_config = OidcConfig::new(
        &issuer_url,
        &client_id,
        &callback_url,
        Duration::seconds(flow_seconds),
    )?;
    let auth_pool = PgPool::connect(&auth_database_url).await?;
    let engagement_pool = PgPool::connect(&engagement_database_url).await?;
    let oidc = OidcService::discover(auth_pool.clone(), oidc_config).await?;
    let sessions = SessionService::new(
        auth_pool,
        Duration::seconds(absolute_seconds),
        Duration::seconds(idle_seconds),
    )?;
    let engagement_repository = EngagementRepository::new(engagement_pool);
    let mut services = AuthServices::new(
        oidc,
        sessions,
        &app_url,
        &callback_url,
        insecure_loopback_only,
    )?
    .with_engagement_repository(engagement_repository.clone(), engagement_id);
    if let Ok(url) = env::var("MISTRALRS_URL") {
        let model = required_environment("MISTRALRS_MODEL")?;
        let dimension = required_environment("MISTRALRS_DIMENSION")?
            .parse::<usize>()
            .map_err(|_| configuration_error("MISTRALRS_DIMENSION must be a positive integer"))?;
        let provider = MistralRsEmbeddingProvider::new(&url, &model, dimension)?;
        services = services.with_rag(RagServices::new(
            RagRepository::new(engagement_repository.pool().clone()),
            Arc::new(provider),
        ));
    }
    Ok(authenticated_app(demo_state(), services))
}

fn parse_api_port(value: Option<&str>) -> Result<u16, Box<dyn std::error::Error>> {
    let Some(value) = value else {
        return Ok(8080);
    };
    let port = value
        .parse::<u16>()
        .map_err(|_| configuration_error("TAX_API_PORT must be an integer between 1 and 65535"))?;
    if port == 0 {
        return Err(configuration_error(
            "TAX_API_PORT must be an integer between 1 and 65535",
        ));
    }
    Ok(port)
}

fn required_environment(name: &'static str) -> Result<String, Box<dyn std::error::Error>> {
    env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| configuration_error(format!("missing required configuration: {name}")))
}

fn positive_seconds(name: &'static str) -> Result<i64, Box<dyn std::error::Error>> {
    let value = required_environment(name)?
        .parse::<i64>()
        .map_err(|_| configuration_error(format!("{name} must be a positive integer")))?;
    if value <= 0 {
        return Err(configuration_error(format!(
            "{name} must be a positive integer"
        )));
    }
    Ok(value)
}

fn environment_flag(name: &'static str) -> Result<bool, Box<dyn std::error::Error>> {
    match env::var(name).as_deref() {
        Ok("true") => Ok(true),
        Ok("false") | Err(env::VarError::NotPresent) => Ok(false),
        _ => Err(configuration_error(format!(
            "{name} must be 'true' or 'false'"
        ))),
    }
}

fn configuration_error(message: impl Into<String>) -> Box<dyn std::error::Error> {
    Box::new(Error::new(ErrorKind::InvalidInput, message.into()))
}

#[cfg(test)]
mod tests {
    use super::parse_api_port;

    #[test]
    fn parse_api_port_defaults_to_8080() {
        assert_eq!(parse_api_port(None).unwrap(), 8080);
    }

    #[test]
    fn parse_api_port_accepts_valid_override() {
        assert_eq!(parse_api_port(Some("8082")).unwrap(), 8082);
    }

    #[test]
    fn parse_api_port_rejects_zero() {
        assert!(parse_api_port(Some("0")).is_err());
    }

    #[test]
    fn parse_api_port_rejects_non_number() {
        assert!(parse_api_port(Some("not-a-port")).is_err());
    }

    #[test]
    fn parse_api_port_rejects_out_of_range() {
        assert!(parse_api_port(Some("65536")).is_err());
    }
}
