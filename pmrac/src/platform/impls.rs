use chrono::Utc;
use pmrcore::{
    ac::{
        agent::Agent,
        genpolicy::Policy,
        role::Role,
        session::{
            self,
            SessionFactory,
            SessionToken,
        },
        user,
        workflow::State,
    },
    platform::ACPlatform
};
use pmrdb::{
    Backend,
    ConnectorOption,
};
use pmrrbac::Builder as PmrRbacBuilder;
use std::sync::Arc;

use crate::{
    error::{
        AuthenticationError,
        Error,
        PasswordError,
    },
    user::User,
    password::{
        Password,
        PasswordStatus,
    },
    session::Session,
};

use super::*;

#[cfg(feature = "github")]
mod github;

impl Conf {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn pmr_anonymous_reader(mut self, value: bool) -> Self {
        self.pmr_anonymous_reader = value;
        self
    }

    pub fn pmrac_auto_create_db(mut self, value: bool) -> Self {
        self.pmrac_auto_create_db = value;
        self
    }

    pub fn pmrac_db_url(mut self, value: String) -> Self {
        self.pmrac_db_url = value;
        self
    }

    pub async fn build(self) -> Result<Platform, Box<dyn std::error::Error + Send + Sync>> {
        let mut builder = Builder::new()
            .boxed_ac_platform(
                Backend::ac(
                    ConnectorOption::from(&self.pmrac_db_url)
                        .auto_create_db(self.pmrac_auto_create_db)
                )
                .await?
            )
            .pmrrbac_builder(
                PmrRbacBuilder::new()
                    .anonymous_reader(self.pmr_anonymous_reader)
            );

        #[cfg(feature = "github")]
        builder.github_conf(self.github_conf);

        Ok(builder.build())
    }
}

impl Builder {
    pub fn new() -> Self {
        Self {
            pmrrbac_builder: PmrRbacBuilder::new(),
            .. Default::default()
        }
    }

    pub fn ac_platform(mut self, val: impl ACPlatform + 'static) -> Self {
        self.ac_platform = Some(Box::new(val));
        self
    }

    pub fn boxed_ac_platform(mut self, val: Box<dyn ACPlatform>) -> Self {
        self.ac_platform = Some(val);
        self
    }

    pub fn password_autopurge(mut self, val: bool) -> Self {
        self.password_autopurge = val;
        self
    }

    pub fn pmrrbac_builder(mut self, val: PmrRbacBuilder) -> Self {
        self.pmrrbac_builder = val;
        self
    }

    pub fn session_factory(mut self, val: SessionFactory) -> Self {
        self.session_factory = val;
        self
    }

    pub fn build(self) -> Platform {
        Platform(Arc::new(PlatformInner {
            ac_platform: self.ac_platform
                .expect("missing required argument ac_platform"),
            password_autopurge: self.password_autopurge,
            pmrrbac_builder: self.pmrrbac_builder,
            session_factory: self.session_factory,
            #[cfg(feature = "github")]
            github_app: self.github_conf.to_app()
                .map_err(|e| {
                    log::error!("error with github configuration: {e}");
                    e
                })
                .ok(),
        }))
    }
}

impl Platform {
    pub fn backend(&self) -> &dyn ACPlatform {
        self.0.ac_platform.as_ref()
    }
}

// User management.
impl Platform {
    pub async fn create_user(
        &self,
        name: &str,
    ) -> Result<User, Error> {
        let id = self.0.ac_platform.add_user(name).await?;
        self.force_user_id_password(id, Password::New).await?;
        Ok(self.get_user_by_id(id).await?
            .expect("the user should have been created"))
    }

    pub async fn get_user_by_name(
        &self,
        username: &str,
    ) -> Result<Option<User>, Error> {
        let user = self.0.ac_platform.get_user_by_name(username).await?
            .map(|user| User::new(self.clone(), user));
        Ok(user)
    }

    pub async fn get_user_by_id(
        &self,
        id: i64,
    ) -> Result<Option<User>, Error> {
        let user = self.0.ac_platform.get_user_by_id(id).await?
            .map(|user| User::new(self.clone(), user));
        Ok(user)
    }

    pub async fn authenticate_user(
        &self,
        login: &str,
        password: &str,
    ) -> Result<User, Error> {
        let user = self.0.ac_platform.get_user_by_name(login).await?
            .ok_or(AuthenticationError::UnknownUser)?;
        self.verify_user_id_password(user.id, password).await?;
        Ok(User::new(self.clone(), user))
    }

    pub async fn authenticate_user_by_ext_link(
        &self,
        ext_provider: impl AsRef<str>,
        ext_user_id: impl AsRef<str>,
    ) -> Result<User, Error> {
        let link = self.0.ac_platform.get_linked_ext_user(ext_provider.as_ref(), ext_user_id.as_ref())
            .await?
            // TODO I guess leave this as an unknown user for now without an additional disambiguation.
            .ok_or(AuthenticationError::UnknownUser)?;
        let user = self.0.ac_platform.get_user_by_id(link.user_id).await?
            // FIXME This probably should be a DB error due to underlying constraints?
            .ok_or(AuthenticationError::UnknownUser)?;
        Ok(User::new(self.clone(), user))
    }

    pub async fn get_linked_user_by_email_address<S>(
        &self,
        email_address: S,
    ) -> Result<Option<User>, Error>
    where
        S: AsRef<str>,
    {
        if let Some(user) = self.0.ac_platform.get_user_by_email_address(email_address.as_ref()).await? {
            return Ok(Some(User::new(self.clone(), user)));
        }
        Ok(None)
    }

    pub async fn get_linked_user_by_email_addresses<I, S>(
        &self,
        email_addresses: I,
    ) -> Result<Option<User>, Error>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        for eaddr in email_addresses.into_iter() {
            if let Some(user) = self.0.ac_platform.get_user_by_email_address(eaddr.as_ref()).await? {
                return Ok(Some(User::new(self.clone(), user)));
            }
        }
        Ok(None)
    }

    /// Given the external provider, the user id from the external provider, and the email address, create
    /// a new user with the login under the email address, and bind the external provider/identifier and
    /// the email address to the new user.
    pub async fn create_user_by_ext_linked_email(
        &self,
        ext_provider: impl AsRef<str>,
        ext_user_id: impl AsRef<str>,
        email_address: impl AsRef<str>,
    ) -> Result<User, Error> {
        // 1. Create user account using the user's email address as the login name.
        let user = self.create_user(email_address.as_ref()).await?;
        // 2. Also bind the email to the account.
        // TODO There should be a method that creates the email request instead and force the user to verify
        // before being able to log in.
        self.0.ac_platform.add_user_email(user.id(), email_address.as_ref()).await?;
        // 3. Bind the external user identifier under the external provider to the new user.
        self.0.ac_platform.link_ext_user(user.id(), ext_provider.as_ref(), ext_user_id.as_ref()).await?;
        Ok(user)
    }

    /// Find the user linked by said email address or the user with a login equal to that email address, and
    /// bind the resulting user to the external provider/identifier.  Returns `None` if no user is found, or
    /// the user that got successfully bound.
    pub async fn bind_ext_linked_email_to_user(
        &self,
        ext_provider: impl AsRef<str>,
        ext_user_id: impl AsRef<str>,
        email_address: impl AsRef<str>,
    ) -> Result<Option<User>, Error> {
        // TODO This really should go through a verification step, where a message should be generated
        // by the login system to confirm the binding request.
        let email_address = email_address.as_ref();
        let user = if let Some(user) = self.get_linked_user_by_email_address(email_address).await? {
            user
        } else if let Some(user) = self.get_user_by_name(email_address).await? {
            user
        } else {
            return Ok(None);
        };
        self.0.ac_platform.link_ext_user(user.id(), ext_provider.as_ref(), ext_user_id.as_ref()).await?;
        Ok(Some(user))
    }

    pub async fn login_status(
        &self,
        login: &str,
    ) -> Result<(user::User, PasswordStatus), Error> {
        // TODO login can be email also
        // TODO should report this error better, e.g. need an enum for user not exist
        let user = self.0.ac_platform.get_user_by_name(login).await?
            .ok_or(AuthenticationError::UnknownUser)?;
        let result = self.0.ac_platform.get_user_password(user.id).await;
        let password = result
            .as_deref()
            .map(Password::from_database)
            .unwrap_or(Password::Misconfigured);
        Ok((user, password.into()))
    }
}

// Password management

impl Platform {
    /// Set a user's password using the user's id using the provided
    /// `&str` if a new password may be set.  This will only set the
    /// desired password iff the stored password is New or Reset.
    pub async fn new_user_id_password(
        &self,
        id: i64,
        password: &str,
    ) -> Result<(), Error> {
        let result = self.0.ac_platform.get_user_password(id).await;
        let stored_password = result
            .as_deref()
            .map(Password::from_database)
            .unwrap_or(Password::Misconfigured);
        match stored_password {
            Password::New | Password::Reset =>
                self.force_user_id_password(
                    id,
                    Password::new(password)
                ).await,
            Password::Hash(_) => Err(PasswordError::Existing)?,
            Password::Restricted => Err(AuthenticationError::Restricted)?,
            _ => Err(AuthenticationError::MisconfiguredPassword)?,
        }
    }

    /// This verify the incoming string as a raw password against the
    /// hashed version stored in the database.
    pub async fn verify_user_id_password(
        &self,
        id: i64,
        password: &str,
    ) -> Result<(), Error> {
        let result = self.0.ac_platform.get_user_password(id).await;
        let stored_password = result
            .as_deref()
            .map(Password::from_database)
            .unwrap_or(Password::Misconfigured);
        Ok(stored_password.verify(&Password::new(password))?)
    }

    /// Forcibly set a user's password using the user's id using the
    /// provided `Password`
    pub async fn force_user_id_password(
        &self,
        id: i64,
        password: Password<'_>,
    ) -> Result<(), Error> {
        let password_hash = password.to_database()?;
        if self.0.password_autopurge {
            self.0.ac_platform.purge_user_passwords(id).await?;
        }
        self.0.ac_platform.store_user_password(id, &password_hash).await?;
        Ok(())
    }
}

// Agent Policy management

impl Platform {
    pub async fn grant_role_to_user(
        &self,
        user: impl Into<user::User>,
        role: Role,
    ) -> Result<bool, Error> {
        Ok(self.0.ac_platform.grant_role_to_user(
            &user.into(),
            role
        ).await?)
    }

    pub async fn revoke_role_from_user(
        &self,
        user: impl Into<user::User>,
        role: Role,
    ) -> Result<bool, Error> {
        Ok(self.0.ac_platform.revoke_role_from_user(
            &user.into(),
            role,
        ).await?)
    }

    pub async fn res_grant_role_to_agent(
        &self,
        res: &str,
        agent: impl Into<Agent>,
        role: Role,
    ) -> Result<bool, Error> {
        Ok(self.0.ac_platform.res_grant_role_to_agent(
            res,
            &agent.into(),
            role
        ).await?)
    }

    pub async fn res_revoke_role_from_agent(
        &self,
        res: &str,
        agent: impl Into<Agent>,
        role: Role,
    ) -> Result<bool, Error> {
        Ok(self.0.ac_platform.res_revoke_role_from_agent(
            res,
            &agent.into(),
            role,
        ).await?)
    }

    pub async fn get_res_grants_for_res(
        &self,
        res: &str,
    ) -> Result<Vec<(Agent, Vec<Role>)>, Error> {
        Ok(self.0.ac_platform.get_res_grants_for_res(
            res,
        ).await?)
    }

    pub async fn get_res_grants_for_agent(
        &self,
        agent: &Agent,
    ) -> Result<Vec<(String, Vec<Role>)>, Error> {
        Ok(self.0.ac_platform.get_res_grants_for_agent(
            agent,
        ).await?)
    }

    pub async fn assign_policy_to_wf_state(
        &self,
        wf_state: State,
        role: Role,
        action: &str,
    ) -> Result<(), Error> {
        Ok(self.0.ac_platform.assign_policy_to_wf_state(
            wf_state,
            role,
            action,
        ).await?)
    }

    pub async fn remove_policy_from_wf_state(
        &self,
        wf_state: State,
        role: Role,
        action: &str,
    ) -> Result<(), Error> {
        Ok(self.0.ac_platform.remove_policy_from_wf_state(
            wf_state,
            role,
            action,
        ).await?)
    }
}

// Resource management

impl Platform {
    pub async fn get_wf_state_for_res(
        &self,
        res: &str,
    ) -> Result<State, Error> {
        Ok(self.0.ac_platform.get_wf_state_for_res(
            res,
        ).await?)
    }

    pub async fn set_wf_state_for_res(
        &self,
        res: &str,
        wf_state: State,
    ) -> Result<i64, Error> {
        // FIXME use transaction when implemented.
        let ts = Utc::now().timestamp();
        self.0.ac_platform.log_wf_state_for_res(
            res,
            wf_state,
            ts,
        ).await?;
        self.0.ac_platform.set_wf_state_for_res(
            res,
            wf_state,
        ).await?;
        Ok(ts)
    }

    pub async fn generate_policy_for_agent_res(
        &self,
        agent: &Agent,
        res: String,
    ) -> Result<Policy, Error> {
        Ok(self.0.ac_platform.generate_policy_for_agent_res(
            agent,
            res,
        ).await?)
    }
}

// Session management

impl Platform {
    pub async fn new_user_session(
        &self,
        user: User,
        origin: String,
    ) -> Result<Session, Error> {
        // this wouldn't work in stable as trait upcasting is nightly
        // let session = Session::new(
        //     &self,
        //     SessionBackend::save_session(
        //             self.0.ac_platform.as_ref(),
        //             &self.0.session_factory,
        //             user.id(),
        //             origin,
        //         )
        //         .await?,
        //     user,
        // );
        // ... so just inline the trivial `new_user_session` here, at
        // least until this is fully stablized.
        let session = self.0.session_factory.create(user.id(), origin);
        self.0.ac_platform.save_session(&session).await?;
        let session = Session::new(self.clone(), session, user);
        Ok(session)
    }

    pub async fn load_session(
        &self,
        token: SessionToken,
    ) -> Result<Session, Error> {
        // TODO this could use a single SQL/API
        let session = self.0.ac_platform.load_session(token).await?;
        let user = self.get_user_by_id(session.user_id).await?
            .ok_or(AuthenticationError::UnknownUser)?;
        Ok(Session::new(
            self.clone(),
            session,
            user,
        ))
    }

    /// Simply return a list of sessions without the token for the user_id
    pub async fn get_user_sessions(
        &self,
        user_id: i64,
    ) -> Result<Vec<session::Session>, Error> {
        Ok(self.0.ac_platform.get_user_sessions(user_id).await?)
    }

    /// Logout all sessions associated with the user_id.
    pub async fn logout_user(
        &self,
        user_id: i64,
    ) -> Result<(), Error> {
        Ok(self.0.ac_platform.purge_user_sessions(user_id, None).await?)
    }
}

// Login methods

impl Platform {
    pub async fn authenticate_user_login(
        &self,
        login: &str,
        password: &str,
        origin: String,
    ) -> Result<Session, Error> {
        let user = self.authenticate_user(login, password).await?;
        let session = self.new_user_session(user, origin).await?;
        Ok(session)
    }

    // TODO login via some generated token (e.g. account password reset
    // token generated via new user or password reset).
    // pub async fn authenticate_user_token(
    //     &self,
    //     login: &str,
    //     token: &str,
    //     origin: String,
    // ) -> Result<Session, Error> {
    //
    // When adapting for axum-login, its `Credentials` will be a enum listing
    // all possible login credentials from above.
}

// Enforcement

impl Platform {
    /// Simply provide a result with whether or not the agent is
    /// permitted to access the resource with the specified action.
    pub async fn enforce(
        &self,
        agent: impl Into<Agent>,
        res: impl AsRef<str> + ToString,
        action: impl AsRef<str>,
    ) -> Result<bool, Error> {
        let agent = agent.into();
        Ok(self.0.pmrrbac_builder
            .build_with_policy(
                self.generate_policy_for_agent_res(
                    &agent,
                    res.to_string(),
                ).await?,
            )
            .await?
            .enforce(action.as_ref())?)
    }

    /// Same as the simpler enforce method but the result is returned
    /// with the Policy that went into the enforcer.
    pub async fn get_policy_and_enforce(
        &self,
        agent: impl Into<Agent>,
        res: impl AsRef<str> + ToString,
        action: impl AsRef<str>,
    ) -> Result<(Policy, bool), Error> {
        use std::time::Instant;

        let instant = Instant::now();
        let agent = agent.into();
        let policy = self.generate_policy_for_agent_res(
            &agent,
            res.to_string(),
        ).await?;
        let elapsed = instant.elapsed();
        log::trace!("policy acquired from database in {elapsed:?}");

        let instant = Instant::now();
        let enforcer = self.0.pmrrbac_builder
            .build_with_policy(policy.clone())
            .await?;
        let elapsed = instant.elapsed();
        log::trace!("enforcer generated from policy in {elapsed:?}");

        let instant = Instant::now();
        let result = enforcer.enforce(action.as_ref())?;
        let elapsed = instant.elapsed();
        log::trace!("enforcement completed in {elapsed:?}");

        Ok((policy, result))
    }
}
