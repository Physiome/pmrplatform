use std::borrow::Cow;
use thiserror::Error;

#[non_exhaustive]
#[derive(Debug, Error)]
pub enum Error {
    #[error(transparent)]
    Backend(#[from] pmrcore::error::BackendError),
    #[error(transparent)]
    Password(#[from] PasswordError),
    #[error(transparent)]
    Authentication(#[from] AuthenticationError),
    #[error(transparent)]
    Registration(#[from] RegistrationError),
    #[error(transparent)]
    Rbac(#[from] pmrrbac::error::Error),
    #[error("Configuration error: {0}")]
    Configuration(Cow<'static, str>),
}

#[non_exhaustive]
#[derive(Debug, Error, PartialEq)]
pub enum PasswordError {
    #[error(transparent)]
    Argon2(#[from] argon2::password_hash::Error),
    #[error("Existing Password")]
    Existing,
    #[error("Mismatched Password")]
    Mismatched,
    #[error("Wrong Password")]
    Wrong,
    #[error("Not Verifiable")]
    NotVerifiable,
}

#[non_exhaustive]
#[derive(Debug, Error, PartialEq)]
pub enum AuthenticationError {
    #[error(transparent)]
    Password(#[from] PasswordError),
    #[error("User is restricted")]
    Restricted,
    #[error("User is unknown")]
    UnknownUser,
    #[error("User has a misconfigured password")]
    MisconfiguredPassword,
    #[error(transparent)]
    ExternalAuth(#[from] ExternalAuthError),
}

#[non_exhaustive]
#[derive(Debug, Error, PartialEq)]
pub enum ExternalAuthError {
    #[error("Error occurred while connecting to external auth: {0}")]
    Connection(Cow<'static, str>),
    #[error("Error occurred while parsing the response from external auth: {0}")]
    Response(Cow<'static, str>),
}

#[non_exhaustive]
#[derive(Debug, Error, PartialEq)]
pub enum RegistrationError {
    #[error("User name already exists")]
    UserAlreadyExists,
    #[error("Missing email")]
    MissingEmail,
    #[error(transparent)]
    Password(#[from] PasswordError),
}
