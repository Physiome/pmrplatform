use serde::{Deserialize, Serialize};

#[cfg_attr(feature="utoipa", derive(utoipa::ToSchema))]
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
pub struct User {
    pub id: i64,
    pub name: String,
    pub created_ts: i64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct UserEmail {
    pub id: i64,
    pub user_id: i64,
    pub email: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct UserExtLink {
    pub id: i64,
    pub user_id: i64,
    pub ext_provider: String,
    pub ext_user_id: String,
    pub created_ts: i64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct UserPassword {
    pub id: i64,
    pub user_id: i64,
    pub password: String,
    pub created_ts: i64,
}
