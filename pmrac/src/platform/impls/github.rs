use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use reqwest::{
    header::{self, HeaderMap},
    Client,
};
use std::{
    fs::File,
    io::Read,
    time::SystemTime,
};

use crate::{
    platform::{
        github::{App, AppSession, AccessToken, Claim, Error, GitHubConf, TokenSession, User},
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

impl Platform {
    pub fn github_app(&self) -> Result<App, Error> {
        self.0.github_conf.to_app()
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
        let pem_path = self.pem_path
            .as_ref()
            .ok_or(Error::PemPathMissing)?
            .clone();
        Ok(App { app_id, client_id, client_secret, pem_path })
    }
}

impl App {
    pub fn make_session(&self) -> Result<AppSession, Error> {
        let utc = SystemTime::UNIX_EPOCH.elapsed()
            // I mean, the resulting JWT shouldn't work if the system clock is off by > 10 minutes...
            .expect("the system clock shouldn't be set before the unix epoch")
            .as_secs();
        let iat = utc - 60;
        let exp = utc + 600;
        let iss = self.client_id.clone();
        let claims = Claim { iat, exp, iss };

        let mut fd = File::open(&self.pem_path)
            .map_err(|_| Error::PemNotFound)?;

        let mut pem = Vec::new();
        fd.read_to_end(&mut pem)
            .map_err(|_| Error::PemReadError)?;

        let key = EncodingKey::from_rsa_pem(&pem)
            .map_err(|_| Error::PemInvalid)?;

        let jwt = jsonwebtoken::encode(&Header::new(Algorithm::RS512), &claims, &key)
            .map_err(|_| Error::JwtError)?;

        let client_id = self.client_id.clone();
        let client_secret = self.client_secret.clone();
        Ok(AppSession { app: self.clone(), pem, jwt })
    }

    pub fn login_link(&self) -> String {
        format!("https://github.com/login/oauth/authorize?client_id={}", self.client_id)
    }

    async fn request_access_token(&self, code: &str) -> Result<AccessToken, Error> {
        let params = [
            ("client_id", self.client_id.as_str()),
            ("client_secret", self.client_secret.as_str()),
            ("code", &code),
        ];
        let mut headers = HeaderMap::new();
        headers.insert(header::ACCEPT, "application/json".parse().unwrap());
        let client = Client::new();
        let res = client.post("https://github.com/login/oauth/access_token")
            .headers(headers)
            .form(&params)
            .send()
            .await
            .map_err(|_| Error::CodeExchange)?;

        let token = res.json::<AccessToken>().await
            .map_err(|_| Error::AccessTokenParse)?;

        Ok(token)
    }

    pub async fn make_token_session(&self, code: &str) -> Result<TokenSession, Error> {
        let token = self.request_access_token(code).await?;
        Ok(TokenSession { app: self.clone(), token })
    }
}

impl AppSession {
}

impl TokenSession {
    pub async fn get_user(&self) -> Result<User, Error> {
        let client = reqwest::Client::builder()
            .user_agent(APP_USER_AGENT)
            .build()
            .unwrap();
        let res = client.get("https://api.github.com/user")
            .bearer_auth(&self.token.access_token)
            .send()
            .await
            .map_err(|_| Error::Api)?;
        let user = res.json::<User>().await
            .map_err(|_| Error::Api)?;
        Ok(user)
    }
}
