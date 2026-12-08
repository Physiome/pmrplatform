use clap::{
    Parser,
    Subcommand,
};
use pmrac::{
    password::Password,
    platform::Conf,
    Platform,
};
use pmrcore::ac::{
    agent::Agent,
    role::Role,
    workflow::State,
};
#[cfg(feature = "casbin")]
use pmrcore::ac::traits::Enforcer;
#[cfg(feature = "github")]
use std::net::SocketAddr;
use std::{
    collections::HashMap,
    time::Instant,
};

#[derive(Debug, Parser)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
    #[clap(flatten)]
    conf: Conf,
    #[clap(short = 'v', long = "verbose", action = clap::ArgAction::Count)]
    verbose: u8,
}


#[derive(Debug, Subcommand)]
enum Commands {
    #[command(arg_required_else_help = true)]
    User {
        #[command(subcommand)]
        cmd: UserCmd,
    },
    #[command(arg_required_else_help = true)]
    Role {
        #[command(subcommand)]
        cmd: RoleCmd,
    },
    #[command(arg_required_else_help = true)]
    Resource {
        resource: String,
        #[command(subcommand)]
        cmd: ResourceCmd,
    },
    #[command(arg_required_else_help = true)]
    Policy {
        #[command(subcommand)]
        cmd: PolicyCmd,
    },
}

#[derive(Debug, Subcommand)]
enum UserCmd {
    #[command(arg_required_else_help = true)]
    Create {
        name: String,
    },
    #[command(arg_required_else_help = true)]
    Password {
        name: String,
        #[command(subcommand)]
        cmd: PasswordCmd,
    },
    #[command(arg_required_else_help = true)]
    Status {
        name: String,
    },
    #[cfg(feature = "github")]
    #[command(arg_required_else_help = true)]
    Github {
        #[clap(long, value_name = "BIND_ADDR", env = "BIND_ADDR")]
        bind_addr: SocketAddr,
    }
}

#[derive(Debug, Subcommand)]
enum PasswordCmd {
    /// Reports the status of the password
    Check,
    /// Force a password reset
    Reset,
    /// Restrict the user account
    Restrict,
    #[command(arg_required_else_help = true)]
    /// Sets the password for the user
    Set {
        password: String,
    },
}

#[derive(Debug, Subcommand)]
enum RoleCmd {
    #[command(arg_required_else_help = true)]
    Grant {
        login: String,
        #[arg(value_enum)]
        role: Role,
    },
    #[command(arg_required_else_help = true)]
    Revoke {
        login: String,
        #[arg(value_enum)]
        role: Role,
    },
}

#[derive(Debug, Subcommand)]
enum ResourceCmd {
    #[command(arg_required_else_help = true)]
    Role {
        #[command(subcommand)]
        cmd: RoleCmd,
    },
    // use workflow transition instead whenever that gets implemented.
    // for now just provide a way to set the state directly
    #[command(arg_required_else_help = true)]
    State {
        #[arg(value_enum)]
        state: State,
    },
    Status,
}

#[derive(Debug, Subcommand)]
enum PolicyCmd {
    #[command(arg_required_else_help = true)]
    Assign {
        #[arg(value_enum)]
        state: State,
        #[arg(value_enum)]
        role: Role,
        action: String,
    },
    #[command(arg_required_else_help = true)]
    Remove {
        #[arg(value_enum)]
        state: State,
        #[arg(value_enum)]
        role: Role,
        action: String,
    },
    Enforce {
        resource: String,
        action: String,
        user: Option<String>,
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    let args = Cli::parse();
    stderrlog::new()
        .module(module_path!())
        .module("pmrdb")
        .module("pmrrbac")
        .verbosity((args.verbose as usize) + 1)
        .timestamp(stderrlog::Timestamp::Second)
        .init()
        .unwrap();

    let platform = args.conf
        .build()
        .await
        .map_err(anyhow::Error::from_boxed)?;

    match args.command {
        Commands::User { cmd } => {
            parse_user(&platform, cmd).await?;
        },
        Commands::Role { cmd } => {
            parse_role(&platform, cmd).await?;
        },
        Commands::Resource { resource, cmd } => {
            parse_resource(&platform, resource, cmd).await?;
        },
        Commands::Policy { cmd } => {
            parse_policy(&platform, cmd).await?;
        },
    }

    Ok(())
}

async fn parse_user(
    platform: &Platform,
    arg: UserCmd,
) -> anyhow::Result<()> {
    match arg {
        UserCmd::Create { name } => {
            let user = platform.create_user(&name).await?;
            let id = user.id();
            let name = user.name();
            println!("user {name:?} created with id {id}");
        }
        UserCmd::Password { name, cmd } => {
            parse_password(&platform, name, cmd).await?
        }
        UserCmd::Status { name } => {
            use pmrcore::ac::user::User;

            let (
                User { id, name, created_ts },
                password_status
            ) = platform.login_status(&name).await?;
            println!("id: {id}");
            println!("name: {name}");
            println!("created_ts: {created_ts}");
            println!("status: {password_status}");

            // could have not destructured it but getting it done this way for now...
            let agent = Agent::User(User { id, name, created_ts });
            let res_grants = platform.get_res_grants_for_agent(&agent).await?;
            for (res, roles) in res_grants.into_iter() {
                let role = roles.into_iter()
                    .map(<&'static str>::from)
                    .collect::<Vec<_>>()
                    .join(", ");
                println!("role(s) granted for '{res}': [{role}]");
            }
        }
        #[cfg(feature = "github")]
        UserCmd::Github { bind_addr } => {
            github(platform.clone(), bind_addr).await?;
        }
    }
    Ok(())
}

async fn parse_password<'p>(
    platform: &'p Platform,
    login: String,
    arg: PasswordCmd,
) -> anyhow::Result<()> {
    match arg {
        PasswordCmd::Check => {
            let (_, status) = platform.login_status(&login).await?;
            println!("user's password status: {status:?}");
        }
        PasswordCmd::Reset => {
            let (user, _) = platform.login_status(&login).await?;
            platform.force_user_id_password(user.id, Password::Reset).await?;
            println!("forced password reset for {login} on their next login");
        }
        PasswordCmd::Restrict => {
            let (user, _) = platform.login_status(&login).await?;
            platform.force_user_id_password(user.id, Password::Restricted).await?;
            println!("restricted account for {login}");
        }
        PasswordCmd::Set { password } => {
            let (user, _) = platform.login_status(&login).await?;
            platform.force_user_id_password(user.id, Password::new(&password)).await?;
            println!("updated password for user {login}");
        }
    }
    Ok(())
}

async fn parse_role<'p>(
    platform: &'p Platform,
    arg: RoleCmd,
) -> anyhow::Result<()> {
    match arg {
        RoleCmd::Grant { login, role } => {
            let (user, _) = platform.login_status(&login).await?;
            if platform.grant_role_to_user(user, role).await? {
                println!("role {role} granted to {login}");
            } else {
                println!("role {role} was already granted to {login}");
            }
        }
        RoleCmd::Revoke { login, role } => {
            let (user, _) = platform.login_status(&login).await?;
            if platform.revoke_role_from_user(user, role).await? {
                println!("role {role} revoked from {login}");
            } else {
                println!("{login} has no role {role} to be revoked");
            }
        }
    }
    Ok(())
}

async fn parse_resource<'p>(
    platform: &'p Platform,
    resource: String,
    arg: ResourceCmd,
) -> anyhow::Result<()> {
    match arg {
        ResourceCmd::Role { cmd } => {
            parse_resource_role(&platform, resource, cmd).await?
        }
        ResourceCmd::State { state } => {
            platform.set_wf_state_for_res(&resource, state).await?;
            println!("workflow state for resource {resource} set to {state}");
        }
        ResourceCmd::Status => {
            let state = platform.get_wf_state_for_res(&resource).await?;
            println!("workflow state for resource {resource} is: {state}");
            let res_grants = platform.get_res_grants_for_res(&resource).await?;
            for (agent, roles) in res_grants.into_iter() {
                let role = roles.into_iter()
                    .map(<&'static str>::from)
                    .collect::<Vec<_>>()
                    .join(", ");
                println!("{agent} granted role(s) [{role}]");
            }
        }
    }
    Ok(())
}

async fn parse_resource_role<'p>(
    platform: &'p Platform,
    resource: String,
    arg: RoleCmd,
) -> anyhow::Result<()> {
    match arg {
        RoleCmd::Grant { login, role } => {
            let (user, _) = platform.login_status(&login).await?;
            if platform.res_grant_role_to_agent(&resource, user, role).await? {
                println!("role {role} granted to {login} for resource {resource}");
            } else {
                println!("role {role} was already granted to {login} for resource {resource}");
            }
        }
        RoleCmd::Revoke { login, role } => {
            let (user, _) = platform.login_status(&login).await?;
            if platform.res_revoke_role_from_agent(&resource, user, role).await? {
                println!("role {role} revoked from {login} for resource {resource}");
            } else {
                println!("{login} has no role {role} for resource {resource}");
            }
        }
    }
    Ok(())
}

async fn parse_policy<'p>(
    platform: &'p Platform,
    arg: PolicyCmd,
) -> anyhow::Result<()> {
    match arg {
        PolicyCmd::Assign { state, role, action } => {
            platform.assign_policy_to_wf_state(state, role, &action).await?;
            println!(
                "assigned policy: role {role} may use action {action:?} on a resource \
                when the resource is at workflow state {state}."
            );
        },
        PolicyCmd::Remove { state, role, action } => {
            platform.remove_policy_from_wf_state(state, role, &action).await?;
            println!(
                "removed policy: role {role} may use action {action:?} on a resource \
                when the resource is at workflow state {state}."
            );
        },
        PolicyCmd::Enforce { resource, action, user } => {
            // TODO emulate the session workflow
            let instant = Instant::now();
            let agent = match user {
                Some(user) => {
                    let (user, _) = platform.login_status(&user).await?;
                    user.into()
                }
                None => Agent::Anonymous,
            };
            let elapsed = instant.elapsed();
            println!("Acquired login_status for user in {elapsed:?}");
            let instant = Instant::now();
            let (policy, permit) = platform.get_policy_and_enforce(
                agent.clone(),
                &resource,
                &action,
            ).await?;
            let permit = if permit {
                "permitted"
            } else {
                "not permitted"
            };
            let elapsed = instant.elapsed();
            println!("{}", serde_json::to_string_pretty(&policy)?);
            println!(
                "{agent} {permit} access to resource {resource} with action {action:?}; \
                enforcement using the default policy enforcer took {elapsed:?}"
            );

            #[cfg(feature = "casbin")]
            {
                use pmrrbac::casbin::CasbinBuilder;
                let pe_instant = Instant::now();
                let policy_enforcer = CasbinBuilder::new()
                    .anonymous_reader(true)
                    .policy(policy)
                    .build()
                    .await?;
                let elapsed = pe_instant.elapsed();
                log::trace!("casbin enforcer generated from policy in {elapsed:?}");

                let instant = Instant::now();
                let permit = if policy_enforcer.enforce(
                    &agent,
                    &resource,
                    &action,
                )? {
                    "permitted"
                } else {
                    "not permitted"
                };
                let elapsed = instant.elapsed();
                log::trace!("casbin enforcer enforcement completed in {elapsed:?}");

                let elapsed = pe_instant.elapsed();
                println!(
                    "{agent} {permit} access to resource {resource} with action {action:?}; \
                    enforcement using the casbin enforcer took {elapsed:?}"
                );
            }
        }
    }
    Ok(())
}

#[cfg(feature = "github")]
async fn github(platform: Platform, addr: SocketAddr) -> anyhow::Result<()> {
    use axum::{
        extract::{Extension, Request},
        http::StatusCode,
        response::{IntoResponse, Response},
        routing::get,
        Router,
    };
    use tokio::sync::watch;

    #[derive(Clone)]
    struct ShutdownSender(watch::Sender<bool>);

    // This is a simple reference implementation that only deals with pmrac's `Platform` and not the
    // comprehensive `pmrctrl`'s Platform, though this should be enough to get started.
    async fn oauth_handler(
        platform: Extension<Platform>,
        tx: Extension<ShutdownSender>,
        request: Request,
    ) -> Response {
        let _ = tx.0.0.send(true);
        // let app = match platform.github_app() {
        //     Some(app) => app,
        //     None => {
        //         log::error!("github application is not configured");
        //         return (StatusCode::INTERNAL_SERVER_ERROR, "").into_response()
        //     }
        // };
        let query = match serde_urlencoded::from_str::<HashMap<String, String>>(
            request.uri().query().unwrap_or_default(),
        ) {
            Ok(v) => v,
            Err(e) => {
                log::error!("failed to parse incoming query: {e}");
                return (StatusCode::FORBIDDEN, "").into_response()
            }
        };

        let code = if let Some(code) = query.get("code") {
            code
        } else {
            log::error!("no code param was provided to oauth_handler");
            return (StatusCode::FORBIDDEN, "").into_response()
        };
        log::info!("received code: {code}");

        let user = match platform.get_or_register_user_with_github_callback(code).await {
            Ok(user) => user,
            Err(e) => {
                log::error!("Error encountered while trying to authenticate code with callback: {e}");
                return (StatusCode::FORBIDDEN, "").into_response()
            }
        };

        println!("You may be logged in via pmrac as {:?}", user.name());

        // let token_session = match app.make_token_session(code).await {
        //     Ok(v) => v,
        //     Err(e) => {
        //         log::error!("failed to exchange for access token: {e}");
        //         return (StatusCode::FORBIDDEN, "").into_response()
        //     }
        // };
        // log::info!("exchanged code for token_session: {token_session:?}");

        // match token_session.get_user().await {
        //     Ok(user) => {
        //         println!("hello {}, your email is {:?}", user.login, user.email);
        //     }
        //     Err(_) => log::error!("failed to get user"),
        // }
        (StatusCode::OK, "").into_response()
    }

    let app = platform.github_app()
        .expect("github configuration missing");

    let (tx, rx) = watch::channel(false);

    let router = Router::new()
        .route("/login/oauth", get(oauth_handler))
        .layer(Extension(platform.clone()))
        .layer(Extension(ShutdownSender(tx)));

    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();
    log::info!("listening on http://{addr}");
    println!("Please go to <{}> to login with GitHub", app.login_link());
    axum::serve(listener, router.into_make_service())
        .with_graceful_shutdown({
            let rx = rx.clone();
            move || {
                let mut rx = rx.clone();
                async move {
                    let ctrl_c = async {
                        tokio::signal::ctrl_c()
                            .await
                            .expect("failed to install Ctrl+C handler");
                    };
                    tokio::select! {
                        _ = ctrl_c => log::info!("user triggered shutdown"),
                        _ = rx.changed() => log::info!("oauth_handler triggered shutdown"),
                    }
                }
            }
        }())
        .await
        .unwrap();

    Ok(())
}
