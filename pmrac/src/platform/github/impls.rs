use reqwest::header::{self, HeaderMap};
use octorust::{
    auth::{Credentials, InstallationTokenGenerator, JWTCredentials},
    Client,
};
use std::{
    fs::File,
    io::Read,
    time::SystemTime,
};

use crate::{
    error::ExternalAuthError,
    platform::{
        github::{App, AccessToken, Claim, Email, Error, GitHubConf, TokenSession, User},
        Builder, Conf,
    },
    Platform,
};

static APP_USER_AGENT: &str = concat!(env!("CARGO_PKG_NAME"), "/", env!("CARGO_PKG_VERSION"));

impl Conf {
    pub fn github_conf(&mut self, value: GitHubConf) -> &mut Self {
        self.github_conf = value;
        self
    }
}

impl Builder {
    pub fn github_conf(&mut self, value: GitHubConf) -> &mut Self {
        self.github_conf = value;
        self
    }
}

impl GitHubConf {
    pub fn to_app(&self) -> Result<App, Error> {
        let app_id = self.app_id
            .as_ref()
            .ok_or(Error::AppIdMissing)?
            .clone();
        let client_id = self.client_id
            .as_ref()
            .ok_or(Error::ClientIdMissing)?
            .clone();
        let client_secret = self.client_secret
            .as_ref()
            .ok_or(Error::ClientSecretMissing)?
            .clone();
        let der_path = self.der_path
            .as_ref()
            .ok_or(Error::DerPathMissing)?
            .clone();
        Ok(App { app_id, client_id, client_secret, der_path })
    }
}

impl App {
    pub fn login_link(&self) -> String {
        format!("https://github.com/login/oauth/authorize?client_id={}", self.client_id)
    }

    pub fn login_uri(&self) -> String {
        "https://github.com/login/oauth/authorize".to_string()
    }

    pub fn client_id(&self) -> String {
        self.client_id.clone()
    }

    async fn request_access_token(&self, code: &str) -> Result<AccessToken, ExternalAuthError> {
        let params = [
            ("client_id", self.client_id.as_str()),
            ("client_secret", self.client_secret.as_str()),
            ("code", &code),
        ];
        let mut headers = HeaderMap::new();
        headers.insert(header::ACCEPT, "application/json".parse().unwrap());
        let client = reqwest::Client::new();
        let res = client.post("https://github.com/login/oauth/access_token")
            .headers(headers)
            .form(&params)
            .send()
            .await
            .map_err(|e| ExternalAuthError::Connection(
                format!("while trying to request_access_token: {e}").into()
            ))?;

        let token = res.json::<AccessToken>().await
            .map_err(|e| ExternalAuthError::Response(
                format!("while trying to parse response for request_access_token: {e}").into()
            ))?;

        Ok(token)
    }

    pub async fn make_token_session(&self, code: &str) -> Result<TokenSession, ExternalAuthError> {
        self.request_access_token(code).await
            .map(|token| TokenSession { app: self.clone(), token })
    }
}

impl TokenSession {
    pub async fn get_user(&self) -> Result<User, ExternalAuthError> {
        let client = reqwest::Client::builder()
            .user_agent(APP_USER_AGENT)
            .build()
            .unwrap();
        let res = client.get("https://api.github.com/user")
            .bearer_auth(&self.token.access_token)
            .send()
            .await
            .map_err(|e| ExternalAuthError::Connection(
                format!("while trying to get_user: {e}").into()
            ))?;
        let user = res.json::<User>().await
            .map_err(|e| ExternalAuthError::Response(
                format!("while trying to parse response for get_user: {e}").into()
            ))?;
        Ok(user)
    }

    pub async fn get_emails(&self) -> Result<Vec<Email>, ExternalAuthError> {
        let client = reqwest::Client::builder()
            .user_agent(APP_USER_AGENT)
            .build()
            .unwrap();
        let res = client.get("https://api.github.com/user/emails")
            .bearer_auth(&self.token.access_token)
            .send()
            .await
            .map_err(|e| ExternalAuthError::Connection(
                format!("while trying to get_emails: {e}").into()
            ))?;
        let emails = res.json::<Vec<Email>>().await
            .map_err(|e| ExternalAuthError::Response(
                format!("while trying to parse response for get_emails: {e}").into()
            ))?;
        Ok(emails)
    }
}
