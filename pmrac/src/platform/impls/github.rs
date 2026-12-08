use crate::{
    error::{
        AuthenticationError,
        Error,
        RegistrationError,
    },
    platform::{
        github::App,
        Platform,
    },
    session::Session,
    user::User,
};

const GITHUB_COM: &str = "github.com";

impl Platform {
    pub fn github_app(&self) -> Option<App> {
        self.0.github_app.clone()
    }

    /// Authenticate a user with the code sent by GitHub to the callback handler.
    ///
    /// This currently implies creating a new user if the information provided does not lead to an existing
    /// user, see [`get_or_register_user_with_github_callback`].
    pub async fn authenticate_user_with_github_callback(
        &self,
        code: impl AsRef<str>,
        origin: String,
    ) -> Result<Session, Error> {
        let user = self.get_or_register_user_with_github_callback(code).await?;
        let session = self.new_user_session(user, origin).await?;
        Ok(session)
    }

    /// Get or register user with the code provided by GitHub's callback.
    ///
    /// If the user is already bounded to a local user, return the user.  Otherwise the email provided will
    /// be used to check to see if the user might also be registered here, if not, a new user will be created
    /// using the verified (primary) email address as the login name.
    pub async fn get_or_register_user_with_github_callback(
        &self,
        code: impl AsRef<str>,
    ) -> Result<User, Error> {
        let app = self.0.github_app
            .clone()
            .ok_or_else(|| Error::Configuration("GitHub App configuration is incomplete".into()))?;
        let token_session = app.make_token_session(code.as_ref()).await
            .map_err(AuthenticationError::from)?;
        let gh_user = token_session.get_user().await
            .map_err(AuthenticationError::from)?;
        let gh_user_id = gh_user.id.to_string();

        // 1. Attempt to authenticate the user by the link.
        match self.authenticate_user_by_ext_link(GITHUB_COM, &gh_user_id).await {
            // 1.1. Successfully matched a user, return this.
            Ok(user) => return Ok(user),
            // 1.2. Successfully determined that no user matched from the provided credentials.
            Err(Error::Authentication(_)) => (),
            Err(e) => return Err(e),
        }

        // 2. Attempt to find a matching email from a local account from one of the email addresses that
        //    are associated with the GitHub user.
        let email_addrs = token_session.get_emails().await
            .map_err(AuthenticationError::from)?;

        let mut email_iter = email_addrs.into_iter().filter(|v| v.verified).peekable();
        // Track the two different kinds of possible email addresses in the event user creation is required.
        let verified_addr = if let Some(v) = email_iter.peek() {
            Some(v.email.clone())
        } else {
            None
        };
        let mut primary_addr = None;

        for item in email_iter {
            // 2.1. Found user with the same username as the email or the user linked by the email address,
            //      if the provided email address from GitHub is verified.
            if let Ok(Some(user)) = self.bind_ext_linked_email_to_user(
                GITHUB_COM,
                &gh_user_id,
                &item.email,
            )
            .await {
                // 2.2. If we had a match email or user name, bind it to this user and return to mark this
                //      as a successful login.
                return Ok(user);
            }
            // Only record the first primary.
            if primary_addr.is_none() && item.primary {
                primary_addr = Some(item.email);
            }
        }

        // 3. None of the provided emails matched an existing user, implying the user does not currently
        //    exist in this system.  Currently this triggers the creation of the user, though the user
        //    could be prompted on whether they wish to create the user, but given the desire to lower the
        //    friction the user creation and login is done straight away here.
        let email_addr = primary_addr
            .or(verified_addr)
            .ok_or(RegistrationError::MissingEmail)?;

        // 4. Create user account using the user's verified (primary) email address as the login name,
        //    bind the GitHub user id to the resulting user along with the email to the new account.
        let user = self.create_user_by_ext_linked_email(GITHUB_COM, &gh_user_id, &email_addr).await?;
        Ok(user)
    }
}
