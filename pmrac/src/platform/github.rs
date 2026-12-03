use camino::Utf8PathBuf;
#[cfg(feature = "clap")]
use clap::Parser;
use serde::{Serialize, Deserialize};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Failed to parse access token")]
    AccessTokenParse,
    #[error("Failed to access GitHub API")]
    Api,
    #[error("App ID must be provided")]
    AppIdMissing,
    #[error("Client ID must be provided")]
    ClientIdMissing,
    #[error("Client secret must be provided")]
    ClientSecretMissing,
    #[error("Failed to exchange code for access token")]
    CodeExchange,
    #[error("Error creating JWT")]
    JwtError,
    #[error("PEM file invalid")]
    PemInvalid,
    #[error("PEM file not found")]
    PemNotFound,
    #[error("PEM path must be provided")]
    PemPathMissing,
    #[error("Error reading PEM file")]
    PemReadError,
}

/// Contain the basic configuration for a GitHub App.
#[derive(Clone, Debug, Default)]
#[cfg_attr(feature = "clap", derive(Parser))]
pub struct GitHubConf {
    #[cfg_attr(feature = "clap", clap(long, value_name = "GITHUB_APP_ID", env = "GITHUB_APP_ID"))]
    pub app_id: Option<i64>,
    #[cfg_attr(feature = "clap", clap(long, value_name = "GITHUB_CLIENT_ID", env = "GITHUB_CLIENT_ID"))]
    pub client_id: Option<String>,
    #[cfg_attr(feature = "clap", clap(long, value_name = "GITHUB_CLIENT_SECRET", env = "GITHUB_CLIENT_SECRET"))]
    pub client_secret: Option<String>,
    #[cfg_attr(feature = "clap", clap(long, value_name = "GITHUB_PEM_PATH", env = "GITHUB_PEM_PATH"))]
    pub pem_path: Option<Utf8PathBuf>,
}

#[derive(Clone, Debug, Deserialize)]
pub(super) struct AccessToken {
    pub(super) access_token: String,
    pub(super) refresh_token: String,
}

/// The basic yet complete GitHub app definition.
#[derive(Clone, Debug)]
pub struct App {
    pub(super) app_id: i64,
    pub(super) client_id: String,
    pub(super) client_secret: String,
    pub(super) pem_path: Utf8PathBuf,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Claim {
    pub(super) iat: u64,
    pub(super) exp: u64,
    pub(super) iss: String,
}

/// An active GitHub App session.
#[derive(Clone, Debug)]
pub struct AppSession {
    pub(super) app: App,
    pub(super) pem: Vec<u8>,
    pub(super) jwt: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct User {
    pub login: String,
    pub email: Option<String>,
}

/// An active GitHub session bound to an access token.
#[derive(Clone, Debug)]
pub struct TokenSession {
    pub(super) app: App,
    pub(super) token: AccessToken,
}

mod impls;
