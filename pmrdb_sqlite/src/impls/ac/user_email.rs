use async_trait::async_trait;
use pmrcore::{
    ac::{
        traits::UserEmailBackend,
        user::{
            User,
            UserEmail,
        },
    },
    error::BackendError,
};

use crate::{
    SqliteBackend,
    chrono::Utc,
};

async fn add_user_email_request_sqlite(
    backend: &SqliteBackend,
    user_id: i64,
    email: &str,
    origin: &str,
    token: &str,
) -> Result<i64, BackendError> {
    let ts = Utc::now().timestamp();
    let id = sqlx::query!(
        r#"
INSERT INTO user_email_bindreq (
    email,
    origin_user_id,
    origin,
    token,
    created_ts
)
VALUES ( ?1, ?2, ?3, ?4, ?5 )
        "#,
        email,
        user_id,
        origin,
        token,
        ts,
    )
    .execute(&*backend.pool)
    .await?
    .last_insert_rowid();
    Ok(id)
}

async fn remove_user_email_request_sqlite(
    backend: &SqliteBackend,
    id: i64,
) -> Result<bool, BackendError> {
    Ok(sqlx::query!(
        r#"
DELETE FROM
    user_email_bindreq
WHERE
    id = ?1
        "#,
        id,
    )
    .execute(&*backend.pool)
    .await?
    .rows_affected() > 0)
}

async fn get_user_email_request_token_sqlite(
    backend: &SqliteBackend,
    id: i64,
    user_id: i64,
    email: &str,
) -> Result<Option<String>, BackendError> {
    let result = sqlx::query!(
        r#"
SELECT
    token
FROM
    user_email_bindreq
WHERE
    id = ?1 AND origin_user_id = ?2 AND email = ?3
ORDER BY id DESC
        "#,
        id,
        user_id,
        email,
    )
    .map(|row| row.token)
    .fetch_optional(&*backend.pool)
    .await?;
    Ok(result.flatten())
}

async fn add_user_email_sqlite(
    backend: &SqliteBackend,
    user_id: i64,
    email: &str,
) -> Result<i64, BackendError> {
    let id = sqlx::query!(
        r#"
INSERT INTO user_email (
    user_id,
    email
)
VALUES ( ?1, ?2 )
        "#,
        user_id,
        email,
    )
    .execute(&*backend.pool)
    .await?
    .last_insert_rowid();
    Ok(id)
}

async fn remove_user_email_sqlite(
    backend: &SqliteBackend,
    user_id: i64,
    email: &str,
) -> Result<bool, BackendError> {
    Ok(sqlx::query!(
        r#"
DELETE FROM
    user_email
WHERE
    user_id = ?1 AND email = ?2
        "#,
        user_id,
        email,
    )
    .execute(&*backend.pool)
    .await?
    .rows_affected() > 0)
}


async fn get_user_email_addresses_sqlite(
    backend: &SqliteBackend,
    user_id: i64,
) -> Result<Vec<UserEmail>, BackendError> {
    Ok(sqlx::query_as!(
        UserEmail,
        r#"
SELECT
    id,
    user_id,
    email
FROM
    user_email
WHERE
    user_id = ?1
        "#,
        user_id,
    )
    .fetch_all(&*backend.pool)
    .await?)
}

async fn get_user_by_email_sqlite(
    backend: &SqliteBackend,
    email: &str,
) -> Result<Option<User>, BackendError> {
    let rec = sqlx::query!(r#"
SELECT
    'user'.id,
    'user'.name,
    'user'.created_ts
FROM
    'user'
JOIN
    'user_email' ON 'user'.id == user_email.user_id
WHERE
    email = ?1
        "#,
        email,
    )
    .map(|row| User {
        id: row.id,
        name: row.name,
        created_ts: row.created_ts,
    })
    .fetch_optional(&*backend.pool)
    .await?;
    Ok(rec)
}

#[async_trait]
impl UserEmailBackend for SqliteBackend {
    async fn add_user_email_request(
        &self,
        user_id: i64,
        email: &str,
        origin: &str,
        token: &str,
    ) -> Result<i64, BackendError> {
        add_user_email_request_sqlite(
            &self,
            user_id,
            email,
            origin,
            token,
        ).await
    }

    async fn remove_user_email_request(
        &self,
        id: i64,
    ) -> Result<bool, BackendError> {
        remove_user_email_request_sqlite(&self, id).await
    }

    async fn get_user_email_request_token(
        &self,
        id: i64,
        user_id: i64,
        email: &str,
    ) -> Result<Option<String>, BackendError> {
        get_user_email_request_token_sqlite(
            &self,
            id,
            user_id,
            email,
        ).await
    }

    async fn add_user_email(
        &self,
        user_id: i64,
        email: &str,
    ) -> Result<i64, BackendError> {
        add_user_email_sqlite(
            &self,
            user_id,
            email,
        ).await
    }

    async fn remove_user_email(
        &self,
        user_id: i64,
        email: &str,
    ) -> Result<bool, BackendError> {
        remove_user_email_sqlite(
            &self,
            user_id,
            email,
        ).await
    }

    async fn get_user_email_addresses(
        &self,
        user_id: i64,
    ) -> Result<Vec<UserEmail>, BackendError> {
        get_user_email_addresses_sqlite(&self, user_id).await
    }

    async fn get_user_by_email_address(
        &self,
        email: &str,
    ) -> Result<Option<User>, BackendError> {
        get_user_by_email_sqlite(&self, email).await
    }
}

#[cfg(test)]
pub(crate) mod test {
    use pmrcore::{
        platform::PlatformConnector as _,
        ac::{
            traits::UserBackend,
            traits::UserEmailBackend,
        },
    };
    use crate::SqliteBackend;

    #[async_std::test]
    async fn basic() -> anyhow::Result<()> {
        let backend = SqliteBackend::ac("sqlite::memory:".into())
            .await
            .map_err(anyhow::Error::from_boxed)?;
        let user_id = backend.add_user("test_user").await?;
        let token = "test_token";
        let email = "test_user@example.com";
        let req_id = backend.add_user_email_request(user_id, email, "example.com", token).await?;

        assert!(backend.get_user_by_email_address(email).await?.is_none());
        assert_eq!(
            backend.get_user_email_request_token(req_id, user_id, email).await?.as_deref(),
            Some(token),
        );
        assert!(backend.remove_user_email_request(req_id).await?);
        assert!(!backend.remove_user_email_request(req_id).await?);
        assert!(backend.get_user_email_request_token(req_id, user_id, email).await?.is_none());
        Ok(())
    }

    #[async_std::test]
    async fn email_request_token_workflow() -> anyhow::Result<()> {
        let backend = SqliteBackend::ac("sqlite::memory:".into())
            .await
            .map_err(anyhow::Error::from_boxed)?;
        let user_id = backend.add_user("test_user").await?;
        let token = "test_token";
        let email = "test_user@example.com";
        let req_id = backend.add_user_email_request(user_id, email, "example.com", token).await?;

        assert!(backend.process_email_request(req_id, user_id, email, "wrong_token").await?.is_none());
        assert!(backend.process_email_request(req_id, user_id, "wrong@example.com", token).await?.is_none());

        assert_eq!(backend.process_email_request(req_id, user_id, email,token).await?, Some(true));
        let user = backend.get_user_by_email_address(email).await?
            .expect("user is associated with the provided email address");
        assert_eq!(user.id, user_id);
        assert_eq!(user.name, "test_user");
        Ok(())
    }

    // When a email has already bounded to another account, a request to add that email should not reveal
    // any information about whether or not this email has been associated with another account until the
    // user actually receives the code.
    #[async_std::test]
    async fn email_request_token_workflow_duplicate() -> anyhow::Result<()> {
        let backend = SqliteBackend::ac("sqlite::memory:".into())
            .await
            .map_err(anyhow::Error::from_boxed)?;
        let user_id = backend.add_user("test_user").await?;
        let email = "acct@example.com";
        backend.add_user_email(user_id, email).await?;
        // With the email address bounded to the first user, another user tries to reuse that email.

        let token = "test_token";
        let other_user_id = backend.add_user("other_user").await?;

        // There are zero issues with creating a request in attempt to bind an already bound email address to
        // a different (or same) user account.
        let req_id = backend.add_user_email_request(other_user_id, email, "example.com", token).await?;
        // If the other user acquire the request id and token, e.g. if they are in fact the same entity
        // controlling the same email address, they would be able to attempt to process this request but
        // it will result in a failure like so.
        assert_eq!(backend.process_email_request(req_id, other_user_id, email,token).await?, Some(false));

        // The email address shouldn't be reassociated with the new user account.
        let user = backend.get_user_by_email_address(email).await?
            .expect("user is associated with the provided email address");
        assert_eq!(user.id, user_id);
        // The request will not be dropped for now.
        assert!(backend.get_user_email_request_token(req_id, other_user_id, email).await?.is_some());

        // Attempt to bind the original email address to the existing user account with this address...
        let req_id = backend.add_user_email_request(user_id, email, "example.com", token).await?;
        // ... the request will be sucessful...
        assert_eq!(backend.process_email_request(req_id, user_id, email,token).await?, Some(true));
        // ... with the request dropped due to completion.
        assert!(backend.get_user_email_request_token(req_id, user_id, email).await?.is_none());

        // The user-email association naturally will remain identical.
        let user = backend.get_user_by_email_address(email).await?
            .expect("user is associated with the provided email address");
        assert_eq!(user.id, user_id);
        Ok(())
    }

    #[async_std::test]
    async fn email_association() -> anyhow::Result<()> {
        let backend = SqliteBackend::ac("sqlite::memory:".into())
            .await
            .map_err(anyhow::Error::from_boxed)?;
        let user_id = backend.add_user("test_user").await?;
        let email1 = "test_user+first@example.com";
        let email2 = "test_user+second@example.com";
        let email3 = "test_user+third@example.com";
        backend.add_user_email(user_id, email1).await?;
        backend.add_user_email(user_id, email2).await?;
        backend.add_user_email(user_id, email3).await?;
        let user = backend.get_user_by_email_address(email1).await?
            .expect("user is associated with the provided email address");
        assert_eq!(user.id, user_id);
        assert_eq!(user.name, "test_user");
        let other_record = backend.get_user_by_email_address(email2).await?
            .expect("user is associated with the provided email address");
        assert_eq!(user, other_record);
        let other_record = backend.get_user_by_email_address(email3).await?
            .expect("user is associated with the provided email address");
        assert_eq!(user, other_record);

        let addrs = backend.get_user_email_addresses(user_id).await?;
        assert_eq!(addrs.len(), 3);
        assert!(addrs.iter().any(|v| v.email == email1));
        assert!(addrs.iter().any(|v| v.email == email2));
        assert!(addrs.iter().any(|v| v.email == email3));

        backend.remove_user_email(user_id, email2).await?;
        let addrs = backend.get_user_email_addresses(user_id).await?;
        assert_eq!(addrs.len(), 2);
        assert!(!addrs.iter().any(|v| v.email == email2));
        assert!(backend.get_user_by_email_address(email2).await?.is_none());

        Ok(())
    }

    #[async_std::test]
    async fn duplicate_email() -> anyhow::Result<()> {
        let backend = SqliteBackend::ac("sqlite::memory:".into())
            .await
            .map_err(anyhow::Error::from_boxed)?;
        let user_id1 = backend.add_user("test_user1").await?;
        let user_id2 = backend.add_user("test_user2").await?;
        let email = "test_address@example.com";
        backend.add_user_email(user_id1, email).await?;

        assert!(backend.add_user_email(user_id1, email).await.is_err());
        assert!(backend.add_user_email(user_id2, email).await.is_err());

        Ok(())
    }
}
