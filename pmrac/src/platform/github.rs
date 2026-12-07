use camino::Utf8PathBuf;
#[cfg(feature = "clap")]
use clap::Parser;
use serde::{Serialize, Deserialize};

use crate::error::ExternalAuthError;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Failed to access GitHub API")]
    Api,
    #[error("App ID must be provided")]
    AppIdMissing,
    #[error("Client ID must be provided")]
    ClientIdMissing,
    #[error("Client secret must be provided")]
    ClientSecretMissing,
    #[error("DER file invalid")]
    DerInvalid,
    #[error("DER file not found")]
    DerNotFound,
    #[error("DER path must be provided")]
    DerPathMissing,
    #[error("Error reading DER file")]
    DerReadError,
    #[error("Error creating JWT")]
    JwtError,
    #[error(transparent)]
    ExternalAuth(#[from] ExternalAuthError),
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
    #[cfg_attr(feature = "clap", clap(long, value_name = "GITHUB_DER_PATH", env = "GITHUB_DER_PATH"))]
    pub der_path: Option<Utf8PathBuf>,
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
    pub(super) der_path: Utf8PathBuf,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Claim {
    pub(super) iat: u64,
    pub(super) exp: u64,
    pub(super) iss: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct User {
    pub id: i64,
    pub login: String,
    pub email: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Email {
    pub email: String,
    pub primary: bool,
    pub verified: bool,
}

/// An active GitHub session bound to an user access token.
#[derive(Clone, Debug)]
pub struct TokenSession {
    pub(super) app: App,
    pub(super) token: AccessToken,
}

mod impls;
