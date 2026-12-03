use async_trait::async_trait;
use pmrcore::{
    ac::{
        traits::UserExtLinkBackend,
        user::UserExtLink,
    },
    error::BackendError,
};

use crate::{
    SqliteBackend,
    chrono::Utc,
};

async fn link_ext_user_sqlite(
    backend: &SqliteBackend,
    user_id: i64,
    ext_provider: &str,
    ext_user_id: &str,
) -> Result<UserExtLink, BackendError> {
    let created_ts = Utc::now().timestamp();
    let id = sqlx::query!(
        r#"
INSERT INTO user_ext_link (
    user_id,
    ext_provider,
    ext_user_id,
    created_ts
)
VALUES ( ?1, ?2, ?3, ?4 )
        "#,
        user_id,
        ext_provider,
        ext_user_id,
        created_ts,
    )
    .execute(&*backend.pool)
    .await?
    .last_insert_rowid();
    Ok(UserExtLink {
        id,
        user_id,
        ext_provider: ext_provider.to_string(),
        ext_user_id: ext_user_id.to_string(),
        created_ts,
    })
}

async fn get_user_ext_links_sqlite(
    backend: &SqliteBackend,
    user_id: i64,
) -> Result<Vec<UserExtLink>, BackendError> {
    let result = sqlx::query_as!(
        UserExtLink,
        r#"
SELECT
    id,
    user_id,
    ext_provider,
    ext_user_id,
    created_ts
FROM
    user_ext_link
WHERE
    user_id = ?1
        "#,
        user_id,
    )
    .fetch_all(&*backend.pool)
    .await?;
    Ok(result)
}

async fn get_linked_ext_user_sqlite(
    backend: &SqliteBackend,
    ext_provider: &str,
    ext_user_id: &str,
) -> Result<Option<UserExtLink>, BackendError> {
    let result = sqlx::query_as!(
        UserExtLink,
        r#"
SELECT
    id,
    user_id,
    ext_provider,
    ext_user_id,
    created_ts
FROM
    user_ext_link
WHERE
    ext_provider = ?1 AND ext_user_id = ?2
        "#,
        ext_provider,
        ext_user_id,
    )
    .fetch_optional(&*backend.pool)
    .await?;
    Ok(result)
}

async fn unlink_ext_user_sqlite(
    backend: &SqliteBackend,
    user_id: i64,
    ext_provider: &str,
    ext_user_id: &str,
) -> Result<bool, BackendError> {
    Ok(sqlx::query!(
        r#"
DELETE FROM
    user_ext_link
WHERE
    user_id = ?1 AND ext_provider = ?2 AND ext_user_id = ?3
        "#,
        user_id,
        ext_provider,
        ext_user_id,
    )
    .execute(&*backend.pool)
    .await?
    .rows_affected() > 0)
}


#[async_trait]
impl UserExtLinkBackend for SqliteBackend {
    async fn link_ext_user(
        &self,
        user_id: i64,
        ext_provider: &str,
        ext_user_id: &str,
    ) -> Result<UserExtLink, BackendError> {
        link_ext_user_sqlite(&self, user_id, ext_provider, ext_user_id).await
    }

    async fn get_user_ext_links(
        &self,
        user_id: i64,
    ) -> Result<Vec<UserExtLink>, BackendError> {
        get_user_ext_links_sqlite(&self, user_id).await
    }

    async fn get_linked_ext_user(
        &self,
        ext_provider: &str,
        ext_user_id: &str,
    ) -> Result<Option<UserExtLink>, BackendError> {
        get_linked_ext_user_sqlite(&self, ext_provider, ext_user_id).await
    }

    async fn unlink_ext_user(
        &self,
        user_id: i64,
        ext_provider: &str,
        ext_user_id: &str,
    ) -> Result<bool, BackendError> {
        unlink_ext_user_sqlite(&self, user_id, ext_provider, ext_user_id).await
    }
}

#[cfg(test)]
pub(crate) mod test {
    use pmrcore::{
        platform::PlatformConnector as _,
        ac::{
            traits::UserBackend,
            traits::UserExtLinkBackend,
        },
    };
    use crate::SqliteBackend;

    #[async_std::test]
    async fn basic() -> anyhow::Result<()> {
        let backend = SqliteBackend::ac("sqlite::memory:".into())
            .await
            .map_err(anyhow::Error::from_boxed)?;
        let user_id = backend.add_user("test_user").await?;
        let ext_provider = "some_auth";
        let ext_user_id = "42";

        assert!(backend.get_linked_ext_user(ext_provider, ext_user_id).await?.is_none());

        let linked_user = backend.link_ext_user(user_id, ext_provider, ext_user_id).await?;
        assert_eq!(
            backend.get_linked_ext_user(ext_provider, ext_user_id).await?,
            Some(linked_user.clone()),
        );
        assert_eq!(
            backend.get_user_ext_links(user_id).await?,
            vec![linked_user],
        );
        // Linking again should trigger constraint violation error.
        assert!(backend.link_ext_user(user_id, ext_provider, ext_user_id).await.is_err());
        // User cannot link another account from the same provider
        assert!(backend.link_ext_user(user_id, ext_provider, "123").await.is_err());
        // A given external account link cannot be linked to multiple local users.
        let another_user_id = backend.add_user("another_user").await?;
        assert!(backend.link_ext_user(another_user_id, ext_provider, ext_user_id).await.is_err());

        backend.unlink_ext_user(user_id, ext_provider, ext_user_id).await?;

        assert!(backend.get_linked_ext_user(ext_provider, ext_user_id).await?.is_none());

        // Another user may now do the linkage.
        assert!(backend.link_ext_user(another_user_id, ext_provider, ext_user_id).await.is_ok());
        Ok(())
    }
}
