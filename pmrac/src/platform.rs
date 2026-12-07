#[cfg(feature = "clap")]
use clap::{ArgAction, Parser};
use pmrcore::{
    ac::session::SessionFactory,
    platform::ACPlatform,
};
use pmrrbac::Builder as PmrRbacBuilder;
use std::sync::Arc;

#[cfg(feature = "github")]
mod github;

/// A high level builder to construct a pmrac [`Platform`].
#[derive(Clone, Debug, Default)]
#[cfg_attr(feature = "clap", derive(Parser))]
pub struct Conf {
    #[cfg_attr(feature = "clap", clap(
        long,
        value_name = "PMR_ANONYMOUS_READER",
        env = "PMR_ANONYMOUS_READER",
        action = ArgAction::Set,
        default_value_t = true,
        default_missing_value = "true",
    ))]
    pub pmr_anonymous_reader: bool,
    #[cfg_attr(feature = "clap", clap(
        long,
        value_name = "PMRAC_AUTO_CREATE_DB",
        env = "PMRAC_AUTO_CREATE_DB",
        action = ArgAction::Set,
        default_value_t = true,
        default_missing_value = "true",
    ))]
    pub pmrac_auto_create_db: bool,
    #[cfg_attr(feature = "clap", clap(long, value_name = "PMRAC_DB_URL", env = "PMRAC_DB_URL"))]
    pub pmrac_db_url: String,
    #[cfg(feature = "github")]
    #[cfg_attr(feature = "clap", clap(flatten))]
    pub github_conf: github::GitHubConf,
}

/// A low level builder to construct a pmrac [`Platform`].
#[derive(Default)]
pub struct Builder {
    // platform
    ac_platform: Option<Box<dyn ACPlatform>>,
    // automatically purges all but the most recent passwords
    password_autopurge: bool,
    pmrrbac_builder: PmrRbacBuilder,
    session_factory: SessionFactory,
    #[cfg(feature = "github")]
    github_conf: github::GitHubConf,
}

struct PlatformInner {
    ac_platform: Box<dyn ACPlatform>,
    password_autopurge: bool,
    pmrrbac_builder: PmrRbacBuilder,
    session_factory: SessionFactory,
    #[cfg(feature = "github")]
    github_app: Option<github::App>,
}

/// The pmrac [`Platform`].
#[derive(Clone)]
pub struct Platform(Arc<PlatformInner>);

mod impls;
