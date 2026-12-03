-- Description of externally linked accounts for this user.  This implies credentials for supported external
-- integrations.
CREATE TABLE IF NOT EXISTS user_ext_link (
    id INTEGER PRIMARY KEY NOT NULL,
    user_id INTEGER NOT NULL,
    ext_provider TEXT NOT NULL,
    ext_user_id TEXT NOT NULL,
    created_ts INTEGER NOT NULL,
    FOREIGN KEY(user_id) REFERENCES 'user'(id)
);
-- User can only link to a particular account belonging to a given external provider only once (i.e. no
-- multiple linkages to the same account).
CREATE UNIQUE INDEX IF NOT EXISTS user_ext_link__user_id_ext_provider_ext_user_id
ON user_ext_link(user_id, ext_provider, ext_user_id);
-- A given external account can only be linked to a single local user account.
CREATE UNIQUE INDEX IF NOT EXISTS user_ext_link__ext_provider_ext_user_id
ON user_ext_link(ext_provider, ext_user_id);
-- This puts a restriction on every user such that they may only link only one account per external provider.
CREATE UNIQUE INDEX IF NOT EXISTS user_ext_link__user_id_ext_provider
ON user_ext_link(user_id, ext_provider);
