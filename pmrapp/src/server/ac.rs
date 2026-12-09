use axum::{
    extract::Request,
    http::header,
    response::{IntoResponse, Response},
    Extension, Json,
};
use axum_login::{
    AuthSession,
    Error as AxumLoginError,
};
use axum_login_bearer::BearerTokenSession;
use pmrac::{
    error::Error as ACError,
    axum_login::{
        Authorization,
        Credentials,
    },
    Platform,
};
use pmrcore::ac::{
    agent::Agent,
    user::User,
};
use serde::{Serialize, Deserialize};
use std::collections::HashMap;
use crate::{
    enforcement::PolicyState,
    error::{
        AppError,
        AuthError,
    },
};

pub struct Session(AuthSession<Platform>);

impl From<AuthSession<Platform>> for Session {
    fn from(value: AuthSession<Platform>) -> Self {
        Self(value)
    }
}

impl From<Extension<AuthSession<Platform>>> for Session {
    fn from(value: Extension<AuthSession<Platform>>) -> Self {
        Self(value.0)
    }
}

impl From<Session> for AuthSession<Platform> {
    fn from(value: Session) -> Self {
        value.0
    }
}

impl Session {
    pub async fn enforcer(
        &self,
        resource: impl Into<String>,
        action: impl Into<String>,
    ) -> Result<(), AppError> {
        let backend = &self.0.backend;
        let agent: Agent = self.0.user
            .as_ref()
            .map(|auth| auth.user().into())
            .unwrap_or(Agent::Anonymous);
        let resource = resource.into();
        let action = action.into();
        log::trace!("enforce on: agent={agent} resource={resource:?} action={action:?}");
        if backend
            .enforce(agent.clone(), &resource, action)
            .await
            .map_err(|_| AppError::InternalServerError)?
        {
            Ok(())
        } else {
            Err(AppError::Forbidden)
        }
    }

    // **Important** each component should only invoke this indirectly exactly
    // _once_!  The design has the weakness where each end point has only one
    // enforced policy active at a time.
    pub async fn enforcer_and_policy_state(
        &self,
        resource: impl Into<String>,
        action: impl Into<String>,
    ) -> Result<PolicyState, AppError> {
        let backend = &self.0.backend;
        let agent: Agent = self.0.user
            .as_ref()
            .map(|auth| auth.user().into())
            .unwrap_or(Agent::Anonymous);
        let resource = resource.into();
        let action = action.into();
        log::trace!("enforce on: agent={agent} resource={resource:?} action={action:?}");
        let (policy, result) = backend
            .get_policy_and_enforce(agent.clone(), &resource, action)
            .await
            .map_err(|_| AppError::InternalServerError)?;
        if result {
            let state = backend
                .get_wf_state_for_res(&resource)
                .await
                .map_err(|_| AppError::InternalServerError)?;
            let ps = PolicyState::new(Some(policy), state);
            Ok(ps)
        } else {
            Err(AppError::Forbidden)
        }
    }

    async fn sign_in(&mut self, creds: Credentials) -> Result<Option<String>, AuthError> {
        match self.0.authenticate(creds).await {
            Ok(Some(auth)) => {
                self.0.login(&auth).await
                    .map_err(|_| AuthError::InternalServerError)?;

                // TODO Need to change the API so that login endpoints that do expect this to work,
                // an appropriate error is returned.
                if let Ok(session) = leptos_axum::extract::<BearerTokenSession>().await {
                    session.save().await
                        .map_err(|_| AuthError::InternalServerError)?;
                    Ok(Some(session.encode_token()
                        .ok_or(AuthError::InternalServerError)?))
                } else {
                    // Note that if the user isn't expecting to present a bearer token, this response is
                    // intended as the session is saved by the middleware.
                    Ok(None)
                }
            },
            Ok(None) | Err(AxumLoginError::Backend(ACError::Authentication(_))) => {
                // TODO handle restricted account error differently?
                Err(AuthError::InvalidCredentials)
            },
            Err(_) => Err(AuthError::InternalServerError),
        }
    }

    pub async fn sign_in_with_login_password(
        &mut self,
        login: String,
        password: String,
    ) -> Result<Option<String>, AuthError> {
        let creds = Credentials {
            authorization: Authorization::LoginPassword(login, password),
            origin: "localhost".to_string(),  // TODO plug in remote host
        };
        self.sign_in(creds).await
    }

    pub async fn sign_in_with_github_callback_code(
        &mut self,
        code: String,
    ) -> Result<Option<String>, AuthError> {
        let creds = Credentials {
            authorization: Authorization::GitHubCallback(code),
            origin: "localhost".to_string(),  // TODO plug in remote host
        };
        self.sign_in(creds).await
    }

    pub async fn sign_out(&mut self) -> Result<(), AuthError> {
        // TODO figure out if we want to automatically purge historical records
        // upon logout
        /*
        match self.0.logout().await {
            Ok(Some(s)) => s.logout().await
                .map_err(|_| AuthError::InternalServerError),
            _ => Err(AuthError::InternalServerError),
        }
        */

        self.0.logout().await
            .map(|_| ())
            .map_err(|_| AuthError::InternalServerError)
    }

    pub fn current_user(&self) -> Option<User> {
        self.0.user
            .as_ref()
            .map(|auth| auth.user().clone_inner())
    }
}

pub async fn session() -> Result<Session, AppError> {
    Ok(leptos_axum::extract::<axum::Extension<AuthSession<Platform>>>()
        .await
        .map_err(|_| AppError::InternalServerError)?
        .0
        .into()
    )
}

pub async fn oauth_callback(
    session: Extension<AuthSession<Platform>>,
    request: Request,
) -> Result<Response, AppError> {
    let mut query = serde_urlencoded::from_str::<HashMap<String, String>>(
        request.uri().query().unwrap_or_default()
    )
    .map_err(|_| AppError::Forbidden)?;

    let code = query.remove("code").ok_or(AppError::Forbidden)?;
    let iss = query.remove("iss").ok_or(AppError::Forbidden)?;

    // Call the correct handler identified by the returned ISS.
    if iss == "https://github.com/login/oauth" {
        Session::from(session)
            .sign_in_with_github_callback_code(code)
            .await
            .map_err(|_| AppError::Forbidden)?;
    } else {
        return Err(AppError::Forbidden);
    }
    // Instead of a redirect, use the refresh header to force the browser to also send the cookie that
    // just got set.
    // Ok(Redirect::temporary("/").into_response())
    Ok((
        [
            (header::REFRESH, "0; url=/"),
            (header::CONTENT_TYPE, "text/html"),
        ],
        "<html><body>You are now logged in and are being redirected. If you are not redirected please use <a href=\"/\">this link</a>.</body></html>",
    ).into_response())
}

#[cfg_attr(feature = "utoipa", derive(utoipa::ToSchema))]
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuthTarget {
    client_id: String,
    target: String,
}

#[cfg_attr(feature = "utoipa", utoipa::path(
    get,
    path = "/api/auth/github",
    responses((
        status = 200,
        description = "GitHub login information",
        body = AuthTarget,
    ), AppError),
))]
pub async fn auth_github(
    session: Extension<AuthSession<Platform>>,
) -> Result<Json<AuthTarget>, AppError> {
    let app = session.backend
        .github_app()
        .ok_or(AppError::InternalServerError)?;
    Ok(Json(AuthTarget {
        client_id: app.client_id(),
        target: app.login_uri(),
    }))
}
