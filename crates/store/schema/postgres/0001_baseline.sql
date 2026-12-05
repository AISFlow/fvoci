-- The schema of a PostgreSQL database. Every table of an organization's rows is behind
-- the wall of row-level security (`org_wall`), enabled and forced; the rows every
-- database starts with are the system organization's, so the statements reach them as
-- the system does. The functions come first, then each table after the tables it
-- refers to, with its keys, indexes, triggers and wall; then those rows, and the key
-- from an organization to its default workspace, which closes the circle of the two.
--
-- Identifiers are version 7 UUIDs; times are `timestamptz`, and a time that is not
-- there is NULL, never 0; what is JSON is `jsonb`. The tables of an organization's rows
-- have the organization (`org_id`), which their keys hold. A key from a row of an
-- organization to another begins with the organization, `(org_id, ...)`, and every key
-- has an index its lookup takes: one that begins with its columns, in any order, or
-- with those of them that alone name one row of the parent (a board's identifier,
-- without the organization); a partial one keeps every row where the key's column is
-- not null.
--
-- The functions are the triggers' alone. Each reads the tables of the schema it is made
-- in and nothing a caller's path or temporary schema puts before them: it keeps the path
-- of this file (`SET search_path FROM CURRENT`), which is that schema and then
-- `pg_temp`, last; and nobody but its owner may call it (no EXECUTE for PUBLIC), which a
-- trigger does not ask of whoever fires it. The tables that are written and emptied
-- the most (the queues, the log of a body's updates, the loose objects, the sessions)
-- are vacuumed and analyzed after a fiftieth of their rows changed, not a fifth, and
-- `sessions` keeps a tenth of each page (`fillfactor = 90`) for HOT updates of
-- `last_used_at`. The record of the migrations is written by its owner alone (the end
-- of this file).
--
-- A migration that has been released is never edited: a change is a new file with the
-- next number.

SELECT set_config('fvoci.system', 'on', true);
SELECT set_config('search_path', format('%I, pg_temp', current_schema()), true);

CREATE FUNCTION audit_log_is_kept() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path FROM CURRENT
    AS $$
BEGIN
    IF TG_OP = 'DELETE' AND (
           NOT EXISTS (SELECT 1 FROM organizations WHERE id = OLD.org_id)
           OR (OLD.workspace_id IS NOT NULL
               AND NOT EXISTS (SELECT 1 FROM workspaces WHERE id = OLD.workspace_id))) THEN
        RETURN OLD;
    END IF;
    IF TG_OP = 'UPDATE'
       AND NEW.identity IS NULL
       AND (NEW.id, NEW.org_id, NEW.workspace_id, NEW.actor_id, NEW.actor_kind, NEW.action,
            NEW.target_id, NEW.subject_id, NEW.created_at, NEW.detail)
           IS NOT DISTINCT FROM
           (OLD.id, OLD.org_id, OLD.workspace_id, OLD.actor_id, OLD.actor_kind, OLD.action,
            OLD.target_id, OLD.subject_id, OLD.created_at, OLD.detail)
       AND EXISTS (SELECT 1 FROM users
                   WHERE id IN (OLD.actor_id, OLD.subject_id) AND erase_started_at IS NOT NULL) THEN
        RETURN NEW;
    END IF;
    RAISE EXCEPTION 'a record of the audit log is not changed or removed'
        USING ERRCODE = 'restrict_violation';
END $$;
REVOKE ALL ON FUNCTION audit_log_is_kept() FROM PUBLIC;

CREATE FUNCTION category_containers_container_of_its_organization() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path FROM CURRENT
    AS $$
BEGIN
    -- A row of no organization is refused by its column, which takes no NULL.
    IF NEW.org_id IS NULL THEN
        RETURN NEW;
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM containers WHERE id = NEW.container_id
        AND org_id IN (NEW.org_id, '00000000-0000-7000-8000-00000000a000')
    ) THEN
        RAISE foreign_key_violation USING
            MESSAGE = 'the board of a category is neither of its organization nor a template';
    END IF;
    RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION category_containers_container_of_its_organization() FROM PUBLIC;

CREATE FUNCTION course_child_of_its_course() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path FROM CURRENT
    AS $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM containers
        WHERE id = NEW.container_id AND org_id = NEW.org_id AND kind = 'course'
    ) THEN
        RETURN NEW;
    END IF;
    -- A course in the trash: its row is kept whole there, a board where it names no kind.
    IF NOT EXISTS (
        SELECT 1 FROM deleted_containers
        WHERE id = NEW.container_id AND org_id = NEW.org_id
          AND COALESCE(container ->> 'kind', 'board') = 'course'
    ) THEN
        RAISE foreign_key_violation USING
            MESSAGE = 'the course of a course record is not a course of its organization';
    END IF;
    RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION course_child_of_its_course() FROM PUBLIC;

CREATE FUNCTION diaries_are_of_a_space() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path FROM CURRENT
    AS $$
BEGIN
    IF NEW.kind = 'diary'
       AND NOT EXISTS (SELECT 1 FROM organizations AS o
                       WHERE o.id = NEW.org_id AND o.kind = 'personal') THEN
        RAISE EXCEPTION 'a diary is of the space of an account: no other workspace has one'
            USING ERRCODE = 'restrict_violation';
    END IF;
    RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION diaries_are_of_a_space() FROM PUBLIC;

CREATE FUNCTION diaries_have_no_link() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path FROM CURRENT
    AS $$
BEGIN
    IF EXISTS (SELECT 1 FROM containers AS c
               WHERE c.id = NEW.container_id AND c.org_id = NEW.org_id AND c.kind = 'diary') THEN
        RAISE EXCEPTION 'a diary has no link' USING ERRCODE = 'restrict_violation';
    END IF;
    RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION diaries_have_no_link() FROM PUBLIC;

-- An intake form takes cards from people outside: it is of a board, and of an
-- organization that people work in together, never of an account's own space.
CREATE FUNCTION board_forms_of_shared_boards() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path FROM CURRENT
    AS $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM containers AS c
                   JOIN organizations AS o ON o.id = c.org_id
                   WHERE c.id = NEW.container_id AND c.org_id = NEW.org_id
                     AND c.kind = 'board' AND o.kind = 'shared') THEN
        RAISE EXCEPTION 'an intake form is of a board of a shared organization'
            USING ERRCODE = 'restrict_violation';
    END IF;
    RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION board_forms_of_shared_boards() FROM PUBLIC;

-- What a card was sent agreeing to is not rewritten: its line goes whole, with the card,
-- and of the line only the form may go, once the form is gone (`form_id` emptied, as the
-- form's key does when the form is deleted; never while the form is there).
CREATE FUNCTION board_form_consents_are_kept() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path FROM CURRENT
    AS $$
BEGIN
    IF NEW.form_id IS NULL
       AND (NEW.org_id, NEW.card_id, NEW.consent_digest, NEW.consent_text, NEW.accepted_at)
           IS NOT DISTINCT FROM
           (OLD.org_id, OLD.card_id, OLD.consent_digest, OLD.consent_text, OLD.accepted_at)
       AND NOT EXISTS (
           SELECT 1 FROM board_forms AS f WHERE f.org_id = OLD.org_id AND f.id = OLD.form_id
       ) THEN
        RETURN NEW;
    END IF;
    RAISE EXCEPTION 'what a card was sent agreeing to is not changed'
        USING ERRCODE = 'restrict_violation';
END $$;
REVOKE ALL ON FUNCTION board_form_consents_are_kept() FROM PUBLIC;

CREATE FUNCTION organizations_keep_their_kind() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path FROM CURRENT
    AS $$
BEGIN
    RAISE EXCEPTION 'an organization does not change its kind or its owner'
        USING ERRCODE = 'restrict_violation';
END $$;
REVOKE ALL ON FUNCTION organizations_keep_their_kind() FROM PUBLIC;

CREATE FUNCTION spaces_have_no_invitations() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path FROM CURRENT
    AS $$
BEGIN
    IF EXISTS (SELECT 1 FROM organizations AS o
               WHERE o.id = NEW.org_id AND o.kind = 'personal') THEN
        RAISE EXCEPTION 'nobody is invited into the space of an account'
            USING ERRCODE = 'restrict_violation';
    END IF;
    RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION spaces_have_no_invitations() FROM PUBLIC;

CREATE FUNCTION spaces_take_their_owner_alone() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path FROM CURRENT
    AS $$
BEGIN
    IF EXISTS (SELECT 1 FROM organizations AS o
               WHERE o.id = NEW.org_id AND o.kind = 'personal'
                 AND o.owner_id IS DISTINCT FROM NEW.user_id) THEN
        RAISE EXCEPTION 'the space of an account has its owner in it and nobody else'
            USING ERRCODE = 'restrict_violation';
    END IF;
    RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION spaces_take_their_owner_alone() FROM PUBLIC;

CREATE FUNCTION uploads_target_of_its_organization() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path FROM CURRENT
    AS $$
BEGIN
    -- A row of no organization is refused by its column, which takes no NULL.
    IF NEW.org_id IS NULL THEN
        RETURN NEW;
    END IF;
    IF NEW.purpose = 'import' THEN
        IF NOT EXISTS (
            SELECT 1 FROM workspaces WHERE id = NEW.container_id AND org_id = NEW.org_id
        ) THEN
            RAISE foreign_key_violation USING
                MESSAGE = 'the workspace of an import is not one of its organization';
        END IF;
    ELSIF NOT EXISTS (
        SELECT 1 FROM containers WHERE id = NEW.container_id AND org_id = NEW.org_id
    ) THEN
        RAISE foreign_key_violation USING
            MESSAGE = 'the board of an upload is not one of its organization';
    END IF;
    RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION uploads_target_of_its_organization() FROM PUBLIC;

CREATE FUNCTION operator_audit_log_is_kept() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path FROM CURRENT
    AS $$
BEGIN
    IF TG_OP = 'DELETE'
       AND OLD.created_at <= CURRENT_TIMESTAMP - INTERVAL '731 days' THEN
        RETURN OLD;
    END IF;
    IF TG_OP = 'UPDATE'
       AND OLD.inspected_at IS NULL
       AND NEW.inspected_at IS NOT NULL
       AND NEW.inspected_by IS NOT NULL
       AND (NEW.id, NEW.actor_user_id, NEW.actor_channel, NEW.client_ip, NEW.user_agent,
            NEW.action, NEW.subject_user_id, NEW.target_org_id, NEW.reason, NEW.outcome,
            NEW.detail, NEW.created_at)
           IS NOT DISTINCT FROM
           (OLD.id, OLD.actor_user_id, OLD.actor_channel, OLD.client_ip, OLD.user_agent,
            OLD.action, OLD.subject_user_id, OLD.target_org_id, OLD.reason, OLD.outcome,
            OLD.detail, OLD.created_at) THEN
        RETURN NEW;
    END IF;
    RAISE EXCEPTION 'a record of the operator audit log is not changed or removed'
        USING ERRCODE = 'restrict_violation';
END $$;
REVOKE ALL ON FUNCTION operator_audit_log_is_kept() FROM PUBLIC;

CREATE FUNCTION admin_privilege_log_is_kept() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path FROM CURRENT
    AS $$
BEGIN
    IF TG_OP = 'DELETE'
       AND OLD.created_at <= CURRENT_TIMESTAMP - INTERVAL '1096 days' THEN
        RETURN OLD;
    END IF;
    RAISE EXCEPTION 'a record of the admin privilege log is not changed or removed'
        USING ERRCODE = 'restrict_violation';
END $$;
REVOKE ALL ON FUNCTION admin_privilege_log_is_kept() FROM PUBLIC;

CREATE FUNCTION privacy_destruction_log_is_kept() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path FROM CURRENT
    AS $$
BEGIN
    IF TG_OP = 'DELETE'
       AND OLD.created_at <= CURRENT_TIMESTAMP - INTERVAL '1096 days' THEN
        RETURN OLD;
    END IF;
    RAISE EXCEPTION 'a record of the privacy destruction log is not changed or removed'
        USING ERRCODE = 'restrict_violation';
END $$;
REVOKE ALL ON FUNCTION privacy_destruction_log_is_kept() FROM PUBLIC;

CREATE FUNCTION user_consent_log_is_kept() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path FROM CURRENT
    AS $$
BEGIN
    IF TG_OP = 'DELETE'
       AND NOT EXISTS (
           SELECT 1 FROM users WHERE id = OLD.user_id AND erase_started_at IS NULL
       ) THEN
        RETURN OLD;
    END IF;
    RAISE EXCEPTION 'a record of the user consent log is not changed or removed'
        USING ERRCODE = 'restrict_violation';
END $$;
REVOKE ALL ON FUNCTION user_consent_log_is_kept() FROM PUBLIC;

-- A notice record may be deleted after three years (nothing in the server does) or
-- with a user row that is deleted. It is changed in three ways only: its delivery's
-- outcome is written once; a claim left undelivered a day is claimed again; and when
-- its account is erased, its user becomes the digest the privacy destruction log names
-- the account by.
CREATE FUNCTION user_privacy_notice_log_is_kept() RETURNS trigger
    LANGUAGE plpgsql
    SET search_path FROM CURRENT
    AS $$
BEGIN
    IF TG_OP = 'DELETE'
       AND (OLD.claimed_at <= CURRENT_TIMESTAMP - INTERVAL '1096 days'
            OR (OLD.user_id IS NOT NULL
                AND NOT EXISTS (SELECT 1 FROM users WHERE id = OLD.user_id))) THEN
        RETURN OLD;
    END IF;
    IF TG_OP = 'UPDATE' AND (NEW.id, NEW.notice_year) IS NOT DISTINCT FROM (OLD.id, OLD.notice_year) THEN
        IF OLD.user_id IS NOT NULL
           AND NEW.user_id IS NULL
           AND NEW.subject_ref IS NOT NULL
           AND EXISTS (
               SELECT 1 FROM users WHERE id = OLD.user_id AND erase_started_at IS NOT NULL
           )
           AND (NEW.policy_version, NEW.claimed_at, NEW.delivered_at, NEW.refused_at)
               IS NOT DISTINCT FROM
               (OLD.policy_version, OLD.claimed_at, OLD.delivered_at, OLD.refused_at) THEN
            RETURN NEW;
        END IF;
        IF OLD.user_id IS NOT NULL
           AND (NEW.user_id, NEW.subject_ref) IS NOT DISTINCT FROM (OLD.user_id, OLD.subject_ref)
           AND OLD.delivered_at IS NULL AND OLD.refused_at IS NULL THEN
            IF (NEW.policy_version, NEW.claimed_at) IS NOT DISTINCT FROM
                   (OLD.policy_version, OLD.claimed_at)
               AND (NEW.delivered_at IS NOT NULL OR NEW.refused_at IS NOT NULL) THEN
                RETURN NEW;
            END IF;
            IF NEW.delivered_at IS NULL AND NEW.refused_at IS NULL
               AND NEW.claimed_at >= OLD.claimed_at + INTERVAL '24 hours' THEN
                RETURN NEW;
            END IF;
        END IF;
    END IF;
    RAISE EXCEPTION 'a record of the user privacy notice log is not changed or removed'
        USING ERRCODE = 'restrict_violation';
END $$;
REVOKE ALL ON FUNCTION user_privacy_notice_log_is_kept() FROM PUBLIC;

CREATE TABLE instance (
    id smallint NOT NULL,
    bootstrapped boolean NOT NULL DEFAULT false,
    terms_version text NOT NULL DEFAULT '',
    privacy_version text NOT NULL DEFAULT '',
    policy_updated_at timestamptz,
    CONSTRAINT instance_pkey PRIMARY KEY (id),
    CONSTRAINT instance_id_check CHECK (id = 1)
);

CREATE TABLE users (
    id uuid NOT NULL,
    username text NOT NULL,
    email text NOT NULL,
    password_hash text NOT NULL,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    deleted_at timestamptz,
    is_admin boolean NOT NULL DEFAULT false,
    display_name text NOT NULL DEFAULT '',
    delete_after timestamptz,
    erase_started_at timestamptz,
    erase_kind text,
    erase_actor_channel text,
    erase_actor_user_id uuid,
    erased_at timestamptz,
    first_name text NOT NULL DEFAULT '',
    last_name text NOT NULL DEFAULT '',
    latin_first_name text NOT NULL DEFAULT '',
    latin_last_name text NOT NULL DEFAULT '',
    custom_name text NOT NULL DEFAULT '',
    name_shown text NOT NULL DEFAULT 'custom_name',
    title text NOT NULL DEFAULT '',
    credentials text NOT NULL DEFAULT '',
    welcomed_at timestamptz,
    password_locked_at timestamptz,
    email_verified_at timestamptz,
    terms_version text,
    terms_accepted_at timestamptz,
    privacy_version text,
    privacy_accepted_at timestamptz,
    age_confirmed_at timestamptz,
    processing_suspended_at timestamptz,
    processing_suspended_reason text,
    origin text NOT NULL DEFAULT 'direct',
    origin_org_name text,
    origin_at timestamptz,
    CONSTRAINT users_pkey PRIMARY KEY (id),
    CONSTRAINT users_origin_check CHECK (origin IN ('direct', 'invitation', 'oidc')),
    CONSTRAINT users_origin_org_check CHECK (origin_org_name IS NULL OR origin <> 'direct'),
    CONSTRAINT users_origin_at_check CHECK (origin_at IS NULL OR origin = 'invitation'),
    CONSTRAINT users_check2 CHECK (erased_at IS NULL OR erase_started_at IS NOT NULL),
    CONSTRAINT users_delete_after_check CHECK (delete_after IS NULL OR deleted_at IS NOT NULL),
    CONSTRAINT users_erase_started_at_check CHECK (erase_started_at IS NULL
        OR deleted_at IS NOT NULL),
    CONSTRAINT users_erase_kind_check
        CHECK (erase_kind IN ('account_erased_grace', 'account_erased_operator')),
    CONSTRAINT users_erase_actor_channel_check
        CHECK (erase_actor_channel IN ('housekeeping', 'web_admin', 'unix_socket')),
    CONSTRAINT users_erase_initiator_check CHECK (
        (erase_kind IS NULL) = (erase_actor_channel IS NULL)
        AND (erase_kind IS NULL OR erase_started_at IS NOT NULL)
        AND (erase_actor_user_id IS NULL OR erase_actor_channel = 'web_admin')
    ),
    CONSTRAINT users_erase_actor_user_id_fkey
        FOREIGN KEY (erase_actor_user_id) REFERENCES users (id) ON DELETE RESTRICT,
    CONSTRAINT users_processing_suspended_check CHECK ((processing_suspended_at IS NULL)
        = (processing_suspended_reason IS NULL))
);
CREATE UNIQUE INDEX users_email_key ON users (lower(email)) WHERE email <> '';
CREATE INDEX users_erase_actor_user_idx ON users (erase_actor_user_id)
    WHERE erase_actor_user_id IS NOT NULL;
CREATE INDEX users_leaving_idx ON users (delete_after)
    WHERE deleted_at IS NOT NULL AND erased_at IS NULL;
CREATE UNIQUE INDEX users_username_key ON users (lower(username)) WHERE username <> '';

CREATE TABLE organizations (
    id uuid NOT NULL,
    name text NOT NULL,
    is_system boolean NOT NULL DEFAULT false,
    default_workspace_id uuid,
    password_login boolean NOT NULL DEFAULT true,
    settings jsonb NOT NULL,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    deleted_at timestamptz,
    public_links boolean NOT NULL DEFAULT true,
    kind text NOT NULL DEFAULT 'shared',
    owner_id uuid,
    created_by uuid,
    allow_copy_out boolean NOT NULL DEFAULT true,
    allow_api_tokens boolean NOT NULL DEFAULT false,
    CONSTRAINT organizations_pkey PRIMARY KEY (id),
    CONSTRAINT organizations_kind_check CHECK (kind IN ('shared', 'personal')),
    CONSTRAINT organizations_owner_of_personal
        CHECK ((kind = 'personal') = (owner_id IS NOT NULL)),
    CONSTRAINT organizations_system_is_no_ones CHECK ((NOT is_system) OR kind = 'shared'),
    CONSTRAINT organizations_created_by_fkey
        FOREIGN KEY (created_by) REFERENCES users (id) ON DELETE SET NULL,
    CONSTRAINT organizations_owner_id_fkey FOREIGN KEY (owner_id) REFERENCES users (id)
);
CREATE INDEX organizations_created_by_idx ON organizations (created_by)
    WHERE created_by IS NOT NULL;
CREATE INDEX organizations_of_people_idx ON organizations (created_at, id)
    WHERE kind = 'shared';
CREATE UNIQUE INDEX organizations_owner_id_key ON organizations (owner_id)
    WHERE owner_id IS NOT NULL;
CREATE UNIQUE INDEX organizations_system_key ON organizations (is_system) WHERE is_system;
CREATE INDEX organizations_default_workspace_idx ON organizations (default_workspace_id)
    WHERE default_workspace_id IS NOT NULL;
CREATE TRIGGER organizations_keep_their_kind BEFORE UPDATE OF kind, owner_id ON organizations
    FOR EACH ROW
    WHEN (new.kind IS DISTINCT FROM old.kind OR new.owner_id IS DISTINCT FROM old.owner_id)
    EXECUTE FUNCTION organizations_keep_their_kind();
ALTER TABLE organizations ENABLE ROW LEVEL SECURITY;
ALTER TABLE organizations FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON organizations USING (
    id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE workspaces (
    id uuid NOT NULL,
    settings jsonb NOT NULL,
    modified_by uuid,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    org_id uuid NOT NULL,
    name text NOT NULL DEFAULT '',
    is_system boolean NOT NULL DEFAULT false,
    deleted_at timestamptz,
    guest_invitations boolean NOT NULL DEFAULT true,
    welcomed_at timestamptz,
    CONSTRAINT workspaces_pkey PRIMARY KEY (id),
    CONSTRAINT workspaces_modified_by_fkey
        FOREIGN KEY (modified_by) REFERENCES users (id) ON DELETE SET NULL,
    CONSTRAINT workspaces_org_id_fkey FOREIGN KEY (org_id) REFERENCES organizations (id)
);
CREATE INDEX workspaces_deleted_idx ON workspaces (deleted_at) WHERE deleted_at IS NOT NULL;
CREATE UNIQUE INDEX workspaces_name_in_use_key ON workspaces (org_id, name)
    WHERE deleted_at IS NULL AND name <> '';
CREATE INDEX workspaces_org_id_idx ON workspaces (org_id);
CREATE UNIQUE INDEX workspaces_scope_key ON workspaces (id, org_id);
CREATE INDEX workspaces_modified_by_idx ON workspaces (modified_by)
    WHERE modified_by IS NOT NULL;
ALTER TABLE workspaces ENABLE ROW LEVEL SECURITY;
ALTER TABLE workspaces FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON workspaces USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE api_tokens (
    id uuid NOT NULL,
    user_id uuid NOT NULL,
    name text NOT NULL,
    token_prefix text NOT NULL,
    token_hash text NOT NULL,
    scope text NOT NULL,
    allow_personal_space boolean NOT NULL DEFAULT false,
    notify_self boolean NOT NULL DEFAULT true,
    origin_provider_id uuid,
    origin_provider_revision bigint,
    origin_issuer text,
    origin_subject text,
    last_used_at timestamptz,
    last_used_address text,
    created_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL,
    revoked_at timestamptz,
    CONSTRAINT api_tokens_pkey PRIMARY KEY (id),
    CONSTRAINT api_tokens_check CHECK (expires_at > created_at),
    CONSTRAINT api_tokens_check1
        CHECK ((origin_provider_id IS NULL) = (origin_provider_revision IS NULL)),
    CONSTRAINT api_tokens_check2 CHECK ((origin_provider_id IS NULL) = (origin_issuer IS NULL)),
    CONSTRAINT api_tokens_name_check CHECK (char_length(name) >= 1 AND char_length(name) <= 80),
    CONSTRAINT api_tokens_scope_check CHECK (scope IN ('read', 'write')),
    CONSTRAINT api_tokens_user_id_fkey
        FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
);
CREATE INDEX api_tokens_origin_provider_idx ON api_tokens (origin_provider_id)
    WHERE origin_provider_id IS NOT NULL;
CREATE UNIQUE INDEX api_tokens_token_hash_key ON api_tokens (token_hash);
CREATE INDEX api_tokens_user_id_idx ON api_tokens (user_id);

CREATE TABLE api_token_workspaces (
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    token_id uuid NOT NULL,
    workspace_id uuid NOT NULL,
    CONSTRAINT api_token_workspaces_pkey PRIMARY KEY (token_id, workspace_id),
    CONSTRAINT api_token_workspaces_org_id_fkey
        FOREIGN KEY (org_id) REFERENCES organizations (id) ON DELETE CASCADE,
    CONSTRAINT api_token_workspaces_token_id_fkey
        FOREIGN KEY (token_id) REFERENCES api_tokens (id) ON DELETE CASCADE,
    CONSTRAINT api_token_workspaces_workspace_org_fkey
        FOREIGN KEY (org_id, workspace_id) REFERENCES workspaces (org_id, id) ON DELETE CASCADE
);
CREATE INDEX api_token_workspaces_workspace_idx ON api_token_workspaces (org_id, workspace_id);
ALTER TABLE api_token_workspaces ENABLE ROW LEVEL SECURITY;
ALTER TABLE api_token_workspaces FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON api_token_workspaces USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE audit_log (
    id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    workspace_id uuid,
    actor_id uuid,
    action text NOT NULL,
    target_id uuid NOT NULL,
    created_at timestamptz NOT NULL,
    subject_id uuid,
    actor_kind text NOT NULL DEFAULT 'person',
    detail text,
    identity text,
    CONSTRAINT audit_log_pkey PRIMARY KEY (id, org_id),
    CONSTRAINT audit_log_action_check CHECK (action IN (
        'self_added_to_container', 'added_to_container', 'org_admin_joined', 'org_admin_left',
        'org_admin_revoked', 'org_admin_granted', 'org_admin_removed', 'org_member_removed',
        'workspace_created', 'workspace_renamed', 'workspace_deleted', 'workspace_restored',
        'public_links_disabled', 'public_links_enabled', 'container_copied_out',
        'copy_out_disabled', 'copy_out_enabled', 'api_tokens_enabled', 'api_tokens_disabled',
        'api_token_revoked', 'oidc_provider_configured', 'oidc_provider_removed',
        'sso_required', 'sso_released', 'oidc_provider_pending_saved',
        'oidc_provider_pending_applied', 'oidc_provider_pending_discarded',
        'password_reset_link_made', 'password_set_by_operator', 'oidc_former_provider_kept',
        'oidc_former_provider_ended', 'oidc_former_provider_lapsed', 'oidc_identity_bound',
        'oidc_identity_carried_over', 'email_verified_by_operator', 'org_ai_updated',
        'org_geo_updated')),
    CONSTRAINT audit_log_actor_check CHECK ((actor_kind = 'person' AND actor_id IS NOT NULL)
        OR (actor_kind IN ('server_operator', 'server') AND actor_id IS NULL)),
    CONSTRAINT audit_log_actor_kind_check
        CHECK (actor_kind IN ('person', 'server_operator', 'server')),
    CONSTRAINT audit_log_place_check CHECK (workspace_id IS NOT NULL OR action IN (
        'org_admin_granted', 'org_admin_removed', 'org_member_removed', 'workspace_created',
        'workspace_renamed', 'workspace_deleted', 'workspace_restored',
        'public_links_disabled', 'public_links_enabled', 'container_copied_out',
        'copy_out_disabled', 'copy_out_enabled', 'api_tokens_enabled', 'api_tokens_disabled',
        'api_token_revoked', 'oidc_provider_configured', 'oidc_provider_removed',
        'sso_required', 'sso_released', 'oidc_provider_pending_saved',
        'oidc_provider_pending_applied', 'oidc_provider_pending_discarded',
        'password_reset_link_made', 'password_set_by_operator', 'oidc_former_provider_kept',
        'oidc_former_provider_ended', 'oidc_former_provider_lapsed', 'oidc_identity_bound',
        'oidc_identity_carried_over', 'email_verified_by_operator', 'org_ai_updated',
        'org_geo_updated')),
    CONSTRAINT audit_log_org_fkey
        FOREIGN KEY (org_id) REFERENCES organizations (id) ON DELETE CASCADE,
    CONSTRAINT audit_log_workspace_org_fkey
        FOREIGN KEY (org_id, workspace_id) REFERENCES workspaces (org_id, id) ON DELETE CASCADE
);
CREATE INDEX audit_log_actor_identity_idx ON audit_log (actor_id) WHERE identity IS NOT NULL;
CREATE INDEX audit_log_org_idx ON audit_log (org_id, created_at) WHERE workspace_id IS NULL;
CREATE INDEX audit_log_subject_identity_idx ON audit_log (subject_id)
    WHERE identity IS NOT NULL;
CREATE INDEX audit_log_workspace_id_idx ON audit_log (workspace_id, created_at);
CREATE INDEX audit_log_org_workspace_idx ON audit_log (org_id, workspace_id);
CREATE TRIGGER audit_log_kept BEFORE DELETE OR UPDATE ON audit_log
    FOR EACH ROW EXECUTE FUNCTION audit_log_is_kept();
ALTER TABLE audit_log ENABLE ROW LEVEL SECURITY;
ALTER TABLE audit_log FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON audit_log USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE containers (
    id uuid NOT NULL,
    workspace_id uuid NOT NULL,
    created_by uuid,
    modified_by uuid,
    visibility text NOT NULL DEFAULT 'private',
    minimum_role text NOT NULL DEFAULT 'editor',
    title text NOT NULL,
    description text NOT NULL,
    icon text NOT NULL,
    show_description boolean NOT NULL,
    is_template boolean NOT NULL,
    is_builtin boolean NOT NULL DEFAULT false,
    template_version bigint NOT NULL DEFAULT 0,
    properties jsonb NOT NULL,
    card_properties jsonb NOT NULL,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    kind text NOT NULL DEFAULT 'board',
    next_card_number bigint NOT NULL DEFAULT 1,
    due_date_property_id text,
    done_when jsonb,
    CONSTRAINT containers_pkey PRIMARY KEY (id),
    CONSTRAINT containers_id_org_id_key UNIQUE (id, org_id),
    CONSTRAINT containers_kind_check CHECK (kind IN ('board', 'wiki', 'diary', 'course', 'trip')),
    CONSTRAINT containers_minimum_role_check
        CHECK (minimum_role IN ('viewer', 'commenter', 'editor')),
    CONSTRAINT containers_visibility_check CHECK (visibility IN ('open', 'private')),
    CONSTRAINT containers_created_by_fkey FOREIGN KEY (created_by) REFERENCES users (id),
    CONSTRAINT containers_modified_by_fkey FOREIGN KEY (modified_by) REFERENCES users (id),
    CONSTRAINT containers_workspace_org_fkey
        FOREIGN KEY (org_id, workspace_id) REFERENCES workspaces (org_id, id)
);
CREATE INDEX containers_created_by_idx ON containers (created_by);
CREATE INDEX containers_workspace_id_is_template_idx ON containers (workspace_id, is_template);
CREATE UNIQUE INDEX containers_workspace_scope_key ON containers (id, workspace_id, org_id);
CREATE INDEX containers_modified_by_idx ON containers (modified_by)
    WHERE modified_by IS NOT NULL;
CREATE TRIGGER diaries_of_a_space
    BEFORE INSERT OR UPDATE OF org_id, workspace_id, kind ON containers
    FOR EACH ROW EXECUTE FUNCTION diaries_are_of_a_space();
ALTER TABLE containers ENABLE ROW LEVEL SECURITY;
ALTER TABLE containers FORCE ROW LEVEL SECURITY;
CREATE POLICY org_templates ON containers FOR SELECT USING (
    org_id = '00000000-0000-7000-8000-00000000a000'
    AND (SELECT NULLIF(current_setting('fvoci.org', true), '')) IS NOT NULL);
CREATE POLICY org_wall ON containers USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE blocks (
    id uuid NOT NULL,
    container_id uuid NOT NULL,
    parent_id uuid,
    created_by uuid,
    modified_by uuid,
    type text NOT NULL,
    title text NOT NULL,
    fields jsonb NOT NULL,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    body jsonb,
    body_version bigint,
    body_text text,
    body_tasks_total bigint NOT NULL DEFAULT 0,
    body_tasks_done bigint NOT NULL DEFAULT 0,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    number bigint,
    body_first_image text,
    -- A card's deadline, from its date property: the day, `YYYY-MM-DD` (a year of four
    -- digits, so that the text orders as the days do), and for a time of day the
    -- instant too, whose day in UTC the day is. A deadline of a whole day has no
    -- instant (`due_at` NULL): it is that day wherever one is.
    due_date text,
    due_at timestamptz,
    is_done boolean NOT NULL DEFAULT false,
    CONSTRAINT blocks_pkey PRIMARY KEY (id),
    CONSTRAINT blocks_container_id_id_key UNIQUE (container_id, id),
    CONSTRAINT blocks_id_org_id_key UNIQUE (id, org_id),
    CONSTRAINT blocks_type_check CHECK (type IN (
        'card', 'view', 'comment', 'attachment', 'page', 'entry', 'unit', 'chapter')),
    CONSTRAINT blocks_container_id_parent_id_fkey
        FOREIGN KEY (container_id, parent_id) REFERENCES blocks (container_id, id),
    CONSTRAINT blocks_container_org_fkey
        FOREIGN KEY (org_id, container_id) REFERENCES containers (org_id, id),
    CONSTRAINT blocks_created_by_fkey FOREIGN KEY (created_by) REFERENCES users (id),
    CONSTRAINT blocks_modified_by_fkey FOREIGN KEY (modified_by) REFERENCES users (id)
);
CREATE UNIQUE INDEX blocks_container_id_number_idx ON blocks (container_id, number);
CREATE INDEX blocks_container_id_parent_id_idx ON blocks (container_id, parent_id);
CREATE INDEX blocks_container_titled_updated_at_idx
    ON blocks (container_id, updated_at DESC, id) WHERE type IN ('card', 'page', 'unit');
CREATE INDEX blocks_container_type_created_at_idx
    ON blocks (container_id, type, created_at, id);
CREATE INDEX blocks_created_by_idx ON blocks (created_by);
CREATE INDEX blocks_due_date_idx ON blocks (container_id, due_date)
    WHERE due_date IS NOT NULL AND is_done = false;
CREATE INDEX blocks_modified_by_idx ON blocks (modified_by);
CREATE INDEX blocks_parent_type_created_at_idx ON blocks (parent_id, type, created_at);
ALTER TABLE blocks ENABLE ROW LEVEL SECURITY;
ALTER TABLE blocks FORCE ROW LEVEL SECURITY;
CREATE POLICY org_templates ON blocks FOR SELECT USING (
    org_id = '00000000-0000-7000-8000-00000000a000'
    AND (SELECT NULLIF(current_setting('fvoci.org', true), '')) IS NOT NULL);
CREATE POLICY org_wall ON blocks USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

-- A board's public intake forms: whoever holds a form's token sends cards to the
-- board without an account. `fields` are the properties asked, `default_properties`
-- and `random_assignment` what the server sets on every card unasked, and
-- `assignment_counts` how many cards each option of the assignment got (its
-- `balanced` strategy). The token is the server's secret, as a public link's is; the
-- admins read it again to copy the address. A form goes with its board, also into the
-- trash, and does not come back with it.
CREATE TABLE board_forms (
    id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    container_id uuid NOT NULL,
    token text NOT NULL,
    title text NOT NULL,
    description text NOT NULL DEFAULT '',
    enabled boolean NOT NULL DEFAULT true,
    submit_label text NOT NULL DEFAULT '',
    thank_you_message text NOT NULL DEFAULT '',
    title_field_label text NOT NULL DEFAULT '',
    fields jsonb NOT NULL DEFAULT '[]',
    default_properties jsonb NOT NULL DEFAULT '{}',
    consent_required boolean NOT NULL DEFAULT false,
    consent_text text NOT NULL DEFAULT '',
    random_assignment jsonb,
    assignment_counts jsonb NOT NULL DEFAULT '{}',
    submission_count bigint NOT NULL DEFAULT 0,
    created_by uuid,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT board_forms_pkey PRIMARY KEY (id),
    CONSTRAINT board_forms_org_id_id_key UNIQUE (org_id, id),
    CONSTRAINT board_forms_token_key UNIQUE (token),
    CONSTRAINT board_forms_token_check CHECK (char_length(token) >= 32),
    CONSTRAINT board_forms_title_check CHECK (char_length(title) BETWEEN 1 AND 200),
    CONSTRAINT board_forms_fields_check CHECK (jsonb_typeof(fields) = 'array'),
    CONSTRAINT board_forms_default_properties_check
        CHECK (jsonb_typeof(default_properties) = 'object'),
    CONSTRAINT board_forms_random_assignment_check
        CHECK (random_assignment IS NULL OR jsonb_typeof(random_assignment) = 'object'),
    CONSTRAINT board_forms_assignment_counts_check
        CHECK (jsonb_typeof(assignment_counts) = 'object'),
    CONSTRAINT board_forms_submission_count_check CHECK (submission_count >= 0),
    CONSTRAINT board_forms_container_org_fkey
        FOREIGN KEY (org_id, container_id) REFERENCES containers (org_id, id) ON DELETE CASCADE,
    CONSTRAINT board_forms_created_by_fkey
        FOREIGN KEY (created_by) REFERENCES users (id) ON DELETE SET NULL
);
CREATE INDEX board_forms_container_id_idx ON board_forms (container_id, created_at, id);
CREATE INDEX board_forms_created_by_idx ON board_forms (created_by)
    WHERE created_by IS NOT NULL;
CREATE TRIGGER board_forms_of_shared_boards
    BEFORE INSERT OR UPDATE OF org_id, container_id ON board_forms
    FOR EACH ROW EXECUTE FUNCTION board_forms_of_shared_boards();
ALTER TABLE board_forms ENABLE ROW LEVEL SECURITY;
ALTER TABLE board_forms FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON board_forms USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

-- What whoever sent a card through a form that asks for consent agreed to: the form's
-- consent text as it was when the card was stored, its digest (the SHA-256 of the
-- text's bytes in lowercase hexadecimal, which the form told and the submission sent
-- back), and when. One line a card, which the board's admins read with it. A line
-- hangs on no block by a key, as a card's activity does: it stays while the card is in
-- the trash, and goes when the card is gone for good, with its board, or with its
-- organization. The form may go first: the line keeps the words, without the form.
CREATE TABLE board_form_consents (
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    card_id uuid NOT NULL,
    form_id uuid,
    consent_digest text NOT NULL,
    consent_text text NOT NULL,
    accepted_at timestamptz NOT NULL,
    CONSTRAINT board_form_consents_pkey PRIMARY KEY (org_id, card_id),
    CONSTRAINT board_form_consents_digest_check CHECK (consent_digest ~ '^[0-9a-f]{64}$'),
    CONSTRAINT board_form_consents_org_id_fkey
        FOREIGN KEY (org_id) REFERENCES organizations (id) ON DELETE CASCADE,
    CONSTRAINT board_form_consents_form_org_fkey
        FOREIGN KEY (org_id, form_id) REFERENCES board_forms (org_id, id)
        ON DELETE SET NULL (form_id)
);
CREATE INDEX board_form_consents_form_idx
    ON board_form_consents (form_id) WHERE form_id IS NOT NULL;
CREATE TRIGGER board_form_consents_are_kept
    BEFORE UPDATE ON board_form_consents
    FOR EACH ROW EXECUTE FUNCTION board_form_consents_are_kept();
ALTER TABLE board_form_consents ENABLE ROW LEVEL SECURITY;
ALTER TABLE board_form_consents FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON board_form_consents USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE body_docs (
    block_id uuid NOT NULL,
    state bytea NOT NULL,
    state_seq bigint NOT NULL,
    log_end bigint NOT NULL,
    projected_seq bigint NOT NULL,
    body_digest bytea NOT NULL,
    epoch bigint NOT NULL,
    last_writer uuid,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    agent_token_id uuid,
    agent_token_name text,
    CONSTRAINT body_docs_pkey PRIMARY KEY (block_id, org_id)
);
ALTER TABLE body_docs ENABLE ROW LEVEL SECURITY;
ALTER TABLE body_docs FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON body_docs USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE body_links (
    source_id uuid NOT NULL,
    target_id uuid NOT NULL,
    container_id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    CONSTRAINT body_links_pkey PRIMARY KEY (source_id, org_id, target_id)
);
CREATE INDEX body_links_target_idx ON body_links (target_id, org_id);
ALTER TABLE body_links ENABLE ROW LEVEL SECURITY;
ALTER TABLE body_links FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON body_links USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE body_updates (
    block_id uuid NOT NULL,
    seq bigint NOT NULL,
    bytes bytea NOT NULL,
    written_by uuid,
    written_at timestamptz NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    actor_token_id uuid,
    CONSTRAINT body_updates_pkey PRIMARY KEY (block_id, org_id, seq),
    CONSTRAINT body_updates_block_org_fkey
        FOREIGN KEY (org_id, block_id) REFERENCES body_docs (org_id, block_id) ON DELETE CASCADE
) WITH (autovacuum_vacuum_scale_factor = 0.02, autovacuum_analyze_scale_factor = 0.02);
ALTER TABLE body_updates ENABLE ROW LEVEL SECURITY;
ALTER TABLE body_updates FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON body_updates USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE body_version_editors (
    block_id uuid NOT NULL,
    version bigint NOT NULL,
    user_id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    CONSTRAINT body_version_editors_pkey PRIMARY KEY (block_id, org_id, version, user_id)
);
CREATE INDEX body_version_editors_user_id_idx ON body_version_editors (user_id);
ALTER TABLE body_version_editors ENABLE ROW LEVEL SECURITY;
ALTER TABLE body_version_editors FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON body_version_editors USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE body_versions (
    block_id uuid NOT NULL,
    version bigint NOT NULL,
    body jsonb,
    body_digest bytea NOT NULL,
    files jsonb NOT NULL,
    kept_at timestamptz NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    cause text NOT NULL DEFAULT 'auto',
    body_bytes bigint NOT NULL DEFAULT 0,
    actor_token_id uuid,
    actor_token_name text,
    CONSTRAINT body_versions_pkey PRIMARY KEY (block_id, org_id, version),
    CONSTRAINT body_versions_body_bytes_check CHECK (body_bytes >= 0),
    CONSTRAINT body_versions_cause_check CHECK (cause IN (
        'auto', 'manual', 'restored', 'agent'))
);
ALTER TABLE body_versions ENABLE ROW LEVEL SECURITY;
ALTER TABLE body_versions FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON body_versions USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE calendar_feed_tokens (
    user_id uuid NOT NULL,
    token_hash text NOT NULL,
    created_at timestamptz NOT NULL,
    last_used_at timestamptz,
    CONSTRAINT calendar_feed_tokens_pkey PRIMARY KEY (user_id),
    CONSTRAINT calendar_feed_tokens_user_id_fkey
        FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX calendar_feed_tokens_token_hash_key ON calendar_feed_tokens (token_hash);

CREATE TABLE card_assignees (
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    container_id uuid NOT NULL,
    card_id uuid NOT NULL,
    user_id uuid NOT NULL,
    CONSTRAINT card_assignees_pkey PRIMARY KEY (org_id, card_id, user_id),
    CONSTRAINT card_assignees_container_id_card_id_fkey
        FOREIGN KEY (container_id, card_id) REFERENCES blocks (container_id, id)
        ON DELETE CASCADE,
    CONSTRAINT card_assignees_container_org_fkey
        FOREIGN KEY (org_id, container_id) REFERENCES containers (org_id, id) ON DELETE CASCADE,
    CONSTRAINT card_assignees_user_id_fkey
        FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
);
CREATE INDEX card_assignees_container_idx ON card_assignees (container_id);
CREATE INDEX card_assignees_user_container_idx
    ON card_assignees (org_id, user_id, container_id);
CREATE INDEX card_assignees_user_idx ON card_assignees (user_id);
CREATE INDEX card_assignees_card_idx ON card_assignees (card_id);
ALTER TABLE card_assignees ENABLE ROW LEVEL SECURITY;
ALTER TABLE card_assignees FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON card_assignees USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE due_reminder_sent (
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    user_id uuid NOT NULL,
    block_id uuid NOT NULL,
    due_date text NOT NULL,
    kind text NOT NULL,
    sent_at timestamptz NOT NULL,
    due_at timestamptz,
    CONSTRAINT due_reminder_sent_pkey PRIMARY KEY (org_id, user_id, block_id, due_date, kind),
    CONSTRAINT due_reminder_sent_kind_check CHECK (kind IN ('day_before', 'due_day')),
    CONSTRAINT due_reminder_sent_org_id_fkey
        FOREIGN KEY (org_id) REFERENCES organizations (id) ON DELETE CASCADE,
    CONSTRAINT due_reminder_sent_user_id_fkey
        FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
);
CREATE INDEX due_reminder_sent_block_idx ON due_reminder_sent (block_id);
CREATE INDEX due_reminder_sent_user_idx ON due_reminder_sent (user_id);
CREATE INDEX due_reminder_sent_sent_at_idx ON due_reminder_sent (sent_at);
ALTER TABLE due_reminder_sent ENABLE ROW LEVEL SECURITY;
ALTER TABLE due_reminder_sent FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON due_reminder_sent USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE card_events (
    id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    container_id uuid NOT NULL,
    card_id uuid NOT NULL,
    actor_id uuid,
    actor_token_name text,
    kind text NOT NULL,
    property_id text,
    before_value jsonb,
    after_value jsonb,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT card_events_pkey PRIMARY KEY (org_id, id),
    CONSTRAINT card_events_kind_check CHECK (kind IN (
        'created', 'title', 'property', 'parent', 'template', 'restored')),
    CONSTRAINT card_events_actor_id_fkey
        FOREIGN KEY (actor_id) REFERENCES users (id) ON DELETE SET NULL,
    CONSTRAINT card_events_org_id_fkey
        FOREIGN KEY (org_id) REFERENCES organizations (id) ON DELETE CASCADE
);
CREATE INDEX card_events_actor_idx ON card_events (actor_id) WHERE actor_id IS NOT NULL;
CREATE INDEX card_events_card_idx ON card_events (card_id, updated_at DESC, id DESC);
ALTER TABLE card_events ENABLE ROW LEVEL SECURITY;
ALTER TABLE card_events FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON card_events USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE categories (
    id uuid NOT NULL,
    name text NOT NULL,
    user_id uuid NOT NULL,
    workspace_id uuid NOT NULL,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    collapsed boolean NOT NULL DEFAULT false,
    type text NOT NULL,
    sort_order bigint NOT NULL DEFAULT 0,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    CONSTRAINT categories_pkey PRIMARY KEY (id),
    CONSTRAINT categories_id_org_id_key UNIQUE (id, org_id),
    CONSTRAINT categories_type_check CHECK (type IN ('system', 'custom')),
    CONSTRAINT categories_user_id_fkey
        FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT categories_workspace_org_fkey
        FOREIGN KEY (org_id, workspace_id) REFERENCES workspaces (org_id, id)
);
CREATE INDEX categories_user_id_workspace_id_idx ON categories (user_id, workspace_id);
CREATE INDEX categories_workspace_idx ON categories (workspace_id, org_id);
ALTER TABLE categories ENABLE ROW LEVEL SECURITY;
ALTER TABLE categories FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON categories USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE category_containers (
    id uuid NOT NULL,
    user_id uuid NOT NULL,
    category_id uuid NOT NULL,
    container_id uuid NOT NULL,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    sort_order bigint NOT NULL DEFAULT 0,
    hidden boolean NOT NULL DEFAULT false,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    CONSTRAINT category_containers_pkey PRIMARY KEY (id),
    CONSTRAINT category_containers_user_id_container_id_org_id_key
        UNIQUE (user_id, container_id, org_id),
    CONSTRAINT category_containers_category_org_fkey
        FOREIGN KEY (org_id, category_id) REFERENCES categories (org_id, id) ON DELETE CASCADE,
    CONSTRAINT category_containers_container_id_fkey
        FOREIGN KEY (container_id) REFERENCES containers (id) ON DELETE CASCADE,
    CONSTRAINT category_containers_user_id_fkey
        FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
);
CREATE INDEX category_containers_category_id_idx ON category_containers (category_id);
CREATE INDEX category_containers_container_id_idx ON category_containers (container_id);
CREATE TRIGGER category_containers_container_of_its_organization
    BEFORE INSERT OR UPDATE OF container_id, org_id ON category_containers
    FOR EACH ROW EXECUTE FUNCTION category_containers_container_of_its_organization();
ALTER TABLE category_containers ENABLE ROW LEVEL SECURITY;
ALTER TABLE category_containers FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON category_containers USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE comment_versions (
    block_id uuid NOT NULL,
    version bigint NOT NULL,
    body jsonb,
    files jsonb NOT NULL,
    written_by uuid,
    written_at timestamptz NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    CONSTRAINT comment_versions_pkey PRIMARY KEY (block_id, org_id, version)
);
CREATE INDEX comment_versions_written_by_idx ON comment_versions (written_by);
ALTER TABLE comment_versions ENABLE ROW LEVEL SECURITY;
ALTER TABLE comment_versions FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON comment_versions USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE container_members (
    container_id uuid NOT NULL,
    user_id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    role text NOT NULL,
    CONSTRAINT container_members_pkey PRIMARY KEY (container_id, user_id),
    CONSTRAINT container_members_role_check CHECK (role IN (
        'admin', 'editor', 'commenter', 'viewer')),
    CONSTRAINT container_members_container_org_fkey
        FOREIGN KEY (org_id, container_id) REFERENCES containers (org_id, id) ON DELETE CASCADE,
    CONSTRAINT container_members_user_id_fkey
        FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
);
CREATE INDEX container_members_user_id_idx ON container_members (user_id);
ALTER TABLE container_members ENABLE ROW LEVEL SECURITY;
ALTER TABLE container_members FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON container_members USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE teams (
    id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    workspace_id uuid NOT NULL,
    name text NOT NULL,
    name_key text NOT NULL,
    CONSTRAINT teams_pkey PRIMARY KEY (id, org_id),
    CONSTRAINT teams_id_workspace_id_org_id_key UNIQUE (id, workspace_id, org_id),
    CONSTRAINT teams_workspace_id_name_key_org_id_key UNIQUE (workspace_id, name_key, org_id),
    CONSTRAINT teams_name_check CHECK (length(name) > 0),
    CONSTRAINT teams_name_key_check CHECK (length(name_key) > 0),
    CONSTRAINT teams_org_id_fkey
        FOREIGN KEY (org_id) REFERENCES organizations (id) ON DELETE CASCADE,
    CONSTRAINT teams_workspace_org_fkey
        FOREIGN KEY (org_id, workspace_id) REFERENCES workspaces (org_id, id) ON DELETE CASCADE
);
CREATE INDEX teams_org_idx ON teams (org_id);
ALTER TABLE teams ENABLE ROW LEVEL SECURITY;
ALTER TABLE teams FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON teams USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE container_teams (
    container_id uuid NOT NULL,
    team_id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    workspace_id uuid NOT NULL,
    role text NOT NULL,
    CONSTRAINT container_teams_pkey PRIMARY KEY (container_id, team_id, org_id),
    CONSTRAINT container_teams_role_check CHECK (role IN ('viewer', 'commenter', 'editor')),
    CONSTRAINT container_teams_container_org_fkey
        FOREIGN KEY (org_id, container_id, workspace_id)
        REFERENCES containers (org_id, id, workspace_id)
        ON DELETE CASCADE,
    CONSTRAINT container_teams_team_org_fkey
        FOREIGN KEY (org_id, team_id, workspace_id) REFERENCES teams (org_id, id, workspace_id)
        ON DELETE CASCADE
);
CREATE INDEX container_teams_team_idx ON container_teams (team_id, org_id);
ALTER TABLE container_teams ENABLE ROW LEVEL SECURITY;
ALTER TABLE container_teams FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON container_teams USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE course_exams (
    id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    container_id uuid NOT NULL,
    title text NOT NULL,
    exam_date text,
    max_score double precision NOT NULL,
    description text NOT NULL DEFAULT '',
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    results_published_at timestamptz,
    published_average_score double precision,
    published_score_bucket bigint,
    published_submission_count bigint,
    CONSTRAINT course_exams_pkey PRIMARY KEY (org_id, id),
    CONSTRAINT course_exams_max_score_check CHECK ((max_score > (0)::double precision)
        AND (max_score <= (1000000000)::double precision))
);
CREATE INDEX course_exams_container_idx
    ON course_exams (org_id, container_id, exam_date, created_at, id);
CREATE TRIGGER course_exams_course_of_its_organization
    BEFORE INSERT OR UPDATE OF container_id, org_id ON course_exams
    FOR EACH ROW EXECUTE FUNCTION course_child_of_its_course();
ALTER TABLE course_exams ENABLE ROW LEVEL SECURITY;
ALTER TABLE course_exams FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON course_exams USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE course_meetings (
    id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    container_id uuid NOT NULL,
    title text NOT NULL,
    starts_at timestamptz NOT NULL,
    location text NOT NULL DEFAULT '',
    unit_ids jsonb NOT NULL DEFAULT '[]',
    presenter_id uuid,
    host_id uuid,
    notes text NOT NULL DEFAULT '',
    notified_at timestamptz,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT course_meetings_pkey PRIMARY KEY (org_id, id)
);
CREATE INDEX course_meetings_container_idx
    ON course_meetings (org_id, container_id, starts_at, id);
CREATE INDEX course_meetings_upcoming_idx ON course_meetings (starts_at)
    WHERE notified_at IS NULL;
CREATE TRIGGER course_meetings_course_of_its_organization
    BEFORE INSERT OR UPDATE OF container_id, org_id ON course_meetings
    FOR EACH ROW EXECUTE FUNCTION course_child_of_its_course();
ALTER TABLE course_meetings ENABLE ROW LEVEL SECURITY;
ALTER TABLE course_meetings FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON course_meetings USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE course_schedules (
    container_id uuid NOT NULL,
    start_date text NOT NULL,
    target_date text NOT NULL,
    study_days smallint NOT NULL,
    updated_at timestamptz NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    CONSTRAINT course_schedules_pkey PRIMARY KEY (container_id, org_id),
    CONSTRAINT course_schedules_study_days_check CHECK (study_days >= 1 AND study_days <= 127)
);
ALTER TABLE course_schedules ENABLE ROW LEVEL SECURITY;
ALTER TABLE course_schedules FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON course_schedules USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE deleted_blocks (
    id uuid NOT NULL,
    container_id uuid NOT NULL,
    parent_id uuid,
    deleted_at timestamptz NOT NULL,
    deleted_by uuid,
    deletion_id uuid NOT NULL,
    block jsonb NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    block_type text NOT NULL DEFAULT '',
    CONSTRAINT deleted_blocks_pkey PRIMARY KEY (id, org_id)
);
CREATE INDEX deleted_blocks_container_deleted_at_idx
    ON deleted_blocks (container_id, deleted_at DESC, id);
CREATE INDEX deleted_blocks_container_type_deleted_at_idx
    ON deleted_blocks (container_id, block_type, deleted_at DESC, id);
CREATE INDEX deleted_blocks_deleted_at_idx ON deleted_blocks (deleted_at);
CREATE INDEX deleted_blocks_deletion_id_idx ON deleted_blocks (deletion_id);
ALTER TABLE deleted_blocks ENABLE ROW LEVEL SECURITY;
ALTER TABLE deleted_blocks FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON deleted_blocks USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE deleted_containers (
    id uuid NOT NULL,
    workspace_id uuid NOT NULL,
    deleted_at timestamptz NOT NULL,
    deleted_by uuid,
    deletion_id uuid NOT NULL,
    container jsonb NOT NULL,
    members jsonb NOT NULL,
    files jsonb NOT NULL,
    places jsonb NOT NULL DEFAULT '[]',
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    team_roles jsonb NOT NULL DEFAULT '[]',
    next_card_number bigint NOT NULL DEFAULT 1,
    trip_snapshot jsonb,
    CONSTRAINT deleted_containers_pkey PRIMARY KEY (id, org_id)
);
CREATE INDEX deleted_containers_deleted_at_idx ON deleted_containers (deleted_at);
CREATE INDEX deleted_containers_workspace_id_idx
    ON deleted_containers (workspace_id, deleted_at);
ALTER TABLE deleted_containers ENABLE ROW LEVEL SECURITY;
ALTER TABLE deleted_containers FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON deleted_containers USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE diary_days (
    container_id uuid NOT NULL,
    day text NOT NULL,
    month_day text NOT NULL,
    entry_id uuid NOT NULL,
    mood text,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    CONSTRAINT diary_days_pkey PRIMARY KEY (container_id, day, org_id),
    CONSTRAINT diary_days_entry_id_org_id_key UNIQUE (entry_id, org_id),
    CONSTRAINT diary_days_entry_org_fkey
        FOREIGN KEY (org_id, entry_id) REFERENCES blocks (org_id, id) ON DELETE CASCADE
);
CREATE INDEX diary_days_month_day_idx ON diary_days (container_id, month_day);
ALTER TABLE diary_days ENABLE ROW LEVEL SECURITY;
ALTER TABLE diary_days FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON diary_days USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE email_changes (
    user_id uuid NOT NULL,
    new_email text NOT NULL,
    token_hash text,
    token_expires_at timestamptz,
    created_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL,
    CONSTRAINT email_changes_pkey PRIMARY KEY (user_id),
    CONSTRAINT email_changes_check CHECK ((token_hash IS NULL) = (token_expires_at IS NULL)),
    CONSTRAINT email_changes_user_id_fkey
        FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
);
CREATE INDEX email_changes_expires_at_idx ON email_changes (expires_at);
CREATE UNIQUE INDEX email_changes_token_hash_key ON email_changes (token_hash);

CREATE TABLE email_reverts (
    token_hash text NOT NULL,
    user_id uuid NOT NULL,
    email text NOT NULL,
    created_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL,
    CONSTRAINT email_reverts_pkey PRIMARY KEY (token_hash),
    CONSTRAINT email_reverts_user_id_fkey
        FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
);
CREATE INDEX email_reverts_email_idx ON email_reverts (lower(email));
CREATE INDEX email_reverts_expires_at_idx ON email_reverts (expires_at);
CREATE INDEX email_reverts_user_id_idx ON email_reverts (user_id, created_at);

CREATE TABLE exam_scores (
    exam_id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    container_id uuid NOT NULL,
    user_id uuid NOT NULL,
    score double precision NOT NULL,
    note text NOT NULL DEFAULT '',
    updated_at timestamptz NOT NULL,
    CONSTRAINT exam_scores_pkey PRIMARY KEY (exam_id, org_id, user_id),
    CONSTRAINT exam_scores_score_check CHECK ((score >= (0)::double precision)
        AND (score <= (1000000000)::double precision))
);
CREATE INDEX exam_scores_container_user_idx ON exam_scores (org_id, container_id, user_id);
CREATE INDEX exam_scores_user_idx ON exam_scores (user_id);
CREATE TRIGGER exam_scores_course_of_its_organization
    BEFORE INSERT OR UPDATE OF container_id, org_id ON exam_scores
    FOR EACH ROW EXECUTE FUNCTION course_child_of_its_course();
ALTER TABLE exam_scores ENABLE ROW LEVEL SECURITY;
ALTER TABLE exam_scores FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON exam_scores USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE favorites (
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    workspace_id uuid NOT NULL,
    user_id uuid NOT NULL,
    target_id uuid NOT NULL,
    target_kind text NOT NULL,
    sort_order bigint NOT NULL DEFAULT 0,
    created_at timestamptz NOT NULL,
    CONSTRAINT favorites_pkey PRIMARY KEY (org_id, user_id, target_id),
    CONSTRAINT favorites_target_kind_check CHECK (target_kind IN (
        'container', 'card', 'page', 'unit')),
    CONSTRAINT favorites_user_id_fkey
        FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT favorites_workspace_org_fkey
        FOREIGN KEY (org_id, workspace_id) REFERENCES workspaces (org_id, id) ON DELETE CASCADE
);
CREATE INDEX favorites_target_idx ON favorites (target_id);
CREATE INDEX favorites_user_workspace_idx ON favorites (user_id, workspace_id, sort_order);
CREATE INDEX favorites_workspace_idx ON favorites (workspace_id, org_id);
ALTER TABLE favorites ENABLE ROW LEVEL SECURITY;
ALTER TABLE favorites FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON favorites USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE file_refs (
    block_id uuid NOT NULL,
    container_id uuid NOT NULL,
    name text NOT NULL,
    in_block boolean NOT NULL DEFAULT true,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    CONSTRAINT file_refs_pkey PRIMARY KEY (block_id, org_id, name)
);
CREATE INDEX file_refs_container_id_name_idx ON file_refs (container_id, name);
ALTER TABLE file_refs ENABLE ROW LEVEL SECURITY;
ALTER TABLE file_refs FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON file_refs USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE file_versions (
    file_id uuid NOT NULL,
    version bigint NOT NULL,
    path text NOT NULL,
    size bigint NOT NULL,
    created_at timestamptz NOT NULL,
    created_by uuid,
    restored_from bigint,
    search_text text,
    search_text_truncated boolean NOT NULL DEFAULT false,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    CONSTRAINT file_versions_pkey PRIMARY KEY (file_id, org_id, version)
);
CREATE INDEX file_versions_created_by_idx ON file_versions (created_by);
CREATE INDEX file_versions_path_idx ON file_versions (path);
ALTER TABLE file_versions ENABLE ROW LEVEL SECURITY;
ALTER TABLE file_versions FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON file_versions USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE files (
    id uuid NOT NULL,
    container_id uuid NOT NULL,
    name text NOT NULL,
    original_name text NOT NULL,
    extension text NOT NULL,
    size bigint NOT NULL,
    path text NOT NULL,
    created_at timestamptz NOT NULL,
    updated_at timestamptz,
    unreferenced_at timestamptz,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    version bigint NOT NULL DEFAULT 1,
    created_by uuid,
    search_text text NOT NULL DEFAULT '',
    search_text_extracted boolean NOT NULL DEFAULT false,
    search_text_truncated boolean NOT NULL DEFAULT false,
    CONSTRAINT files_pkey PRIMARY KEY (id),
    CONSTRAINT files_container_id_name_key UNIQUE (container_id, name),
    CONSTRAINT files_container_org_fkey
        FOREIGN KEY (org_id, container_id) REFERENCES containers (org_id, id) ON DELETE CASCADE
);
CREATE INDEX files_created_by_idx ON files (created_by);
CREATE INDEX files_path_idx ON files (path);
CREATE INDEX files_unreferenced_at_idx ON files (unreferenced_at);
ALTER TABLE files ENABLE ROW LEVEL SECURITY;
ALTER TABLE files FORCE ROW LEVEL SECURITY;
CREATE POLICY org_templates ON files FOR SELECT USING (
    org_id = '00000000-0000-7000-8000-00000000a000'
    AND (SELECT NULLIF(current_setting('fvoci.org', true), '')) IS NOT NULL);
CREATE POLICY org_wall ON files USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE invitations (
    id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    workspace_id uuid NOT NULL,
    role text NOT NULL,
    container_id uuid,
    container_role text,
    token_hash text NOT NULL,
    created_by uuid NOT NULL,
    created_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL,
    max_uses bigint,
    uses bigint NOT NULL DEFAULT 0,
    revoked_at timestamptz,
    parent_id uuid,
    recipient text,
    CONSTRAINT invitations_pkey PRIMARY KEY (id, org_id),
    CONSTRAINT invitations_check CHECK ((role = 'guest') = (container_id IS NOT NULL)),
    CONSTRAINT invitations_check1 CHECK ((role = 'guest') = (container_role IS NOT NULL)),
    CONSTRAINT invitations_container_role_check
        CHECK (container_role IN ('viewer', 'commenter', 'editor')),
    CONSTRAINT invitations_max_uses_check CHECK (max_uses > 0),
    CONSTRAINT invitations_role_check CHECK (role IN ('member', 'guest')),
    CONSTRAINT invitations_container_org_fkey
        FOREIGN KEY (org_id, container_id) REFERENCES containers (org_id, id) ON DELETE CASCADE,
    CONSTRAINT invitations_parent_org_fkey
        FOREIGN KEY (org_id, parent_id) REFERENCES invitations (org_id, id) ON DELETE CASCADE,
    CONSTRAINT invitations_workspace_org_fkey
        FOREIGN KEY (org_id, workspace_id) REFERENCES workspaces (org_id, id) ON DELETE CASCADE
);
CREATE INDEX invitations_created_by_idx ON invitations (created_by);
CREATE INDEX invitations_parent_id_idx ON invitations (parent_id, org_id)
    WHERE parent_id IS NOT NULL;
CREATE UNIQUE INDEX invitations_token_hash_key ON invitations (token_hash);
CREATE INDEX invitations_workspace_id_idx ON invitations (workspace_id, created_at);
CREATE INDEX invitations_container_idx ON invitations (container_id, org_id)
    WHERE container_id IS NOT NULL;
CREATE INDEX invitations_org_idx ON invitations (org_id);
CREATE TRIGGER invitations_of_a_space BEFORE INSERT OR UPDATE OF org_id ON invitations
    FOR EACH ROW EXECUTE FUNCTION spaces_have_no_invitations();
ALTER TABLE invitations ENABLE ROW LEVEL SECURITY;
ALTER TABLE invitations FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON invitations USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE loose_objects (
    path text NOT NULL,
    state text NOT NULL,
    created_at timestamptz NOT NULL,
    retry_at timestamptz NOT NULL,
    attempts bigint NOT NULL DEFAULT 0,
    last_attempt_at timestamptz,
    last_error text NOT NULL DEFAULT '',
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    CONSTRAINT loose_objects_pkey PRIMARY KEY (org_id, path),
    CONSTRAINT loose_objects_state_check CHECK (state IN ('writing', 'doomed'))
) WITH (autovacuum_vacuum_scale_factor = 0.02, autovacuum_analyze_scale_factor = 0.02);
CREATE INDEX loose_objects_path_idx ON loose_objects (path);
CREATE INDEX loose_objects_state_retry_at_idx ON loose_objects (state, retry_at);
ALTER TABLE loose_objects ENABLE ROW LEVEL SECURITY;
ALTER TABLE loose_objects FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON loose_objects USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE meeting_attendance (
    meeting_id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    user_id uuid NOT NULL,
    status text NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT meeting_attendance_pkey PRIMARY KEY (meeting_id, org_id, user_id),
    CONSTRAINT meeting_attendance_status_check CHECK (status IN (
        'present', 'late', 'absent', 'excused'))
);
CREATE INDEX meeting_attendance_meeting_idx ON meeting_attendance (org_id, meeting_id);
CREATE INDEX meeting_attendance_user_idx ON meeting_attendance (user_id);
ALTER TABLE meeting_attendance ENABLE ROW LEVEL SECURITY;
ALTER TABLE meeting_attendance FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON meeting_attendance USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE notification_outbox (
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    recipient_id uuid NOT NULL,
    kind text NOT NULL,
    source_id uuid NOT NULL,
    block_id uuid NOT NULL,
    container_id uuid NOT NULL,
    actor_id uuid,
    seq bigint NOT NULL,
    due_at timestamptz NOT NULL,
    attempts bigint NOT NULL DEFAULT 0,
    actor_token_name text,
    CONSTRAINT notification_outbox_pkey PRIMARY KEY (org_id, recipient_id, kind, source_id),
    CONSTRAINT notification_outbox_kind_check CHECK (kind IN (
        'mention', 'assignment', 'comment', 'review_due', 'meeting_upcoming', 'due_soon',
        'due_today', 'added_to_container'))
) WITH (autovacuum_vacuum_scale_factor = 0.02, autovacuum_analyze_scale_factor = 0.02);
CREATE INDEX notification_outbox_block_idx ON notification_outbox (block_id);
CREATE INDEX notification_outbox_container_idx ON notification_outbox (container_id);
-- In the order the drain reads (`due_at`, then the key): a burst noted at one `now`
-- is read a batch at a time, not sorted whole on every batch.
CREATE INDEX notification_outbox_due_at_idx
    ON notification_outbox (due_at, org_id, recipient_id, kind, source_id);
ALTER TABLE notification_outbox ENABLE ROW LEVEL SECURITY;
ALTER TABLE notification_outbox FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON notification_outbox USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE notifications (
    id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    recipient_id uuid NOT NULL,
    kind text NOT NULL,
    source_id uuid NOT NULL,
    block_id uuid NOT NULL,
    container_id uuid NOT NULL,
    actor_id uuid,
    created_at timestamptz NOT NULL,
    read_at timestamptz,
    made_by uuid,
    updated_at timestamptz NOT NULL,
    times bigint NOT NULL DEFAULT 1,
    doers jsonb NOT NULL DEFAULT '[]',
    counted jsonb NOT NULL DEFAULT '[]',
    actor_token_name text,
    archived_at timestamptz,
    CONSTRAINT notifications_pkey PRIMARY KEY (org_id, id),
    CONSTRAINT notifications_kind_check CHECK (kind IN (
        'mention', 'assignment', 'comment', 'review_due', 'meeting_upcoming', 'due_soon',
        'due_today', 'added_to_container'))
);
CREATE INDEX notifications_block_idx ON notifications (block_id);
CREATE INDEX notifications_container_idx ON notifications (container_id);
CREATE INDEX notifications_id_idx ON notifications (id);
CREATE INDEX notifications_inbox_idx ON notifications (recipient_id, updated_at DESC, id DESC)
    WHERE archived_at IS NULL;
CREATE INDEX notifications_made_by_idx ON notifications (recipient_id, made_by, created_at);
CREATE INDEX notifications_read_at_idx ON notifications (read_at) WHERE read_at IS NOT NULL;
CREATE INDEX notifications_recipient_idx
    ON notifications (recipient_id, updated_at DESC, id DESC);
CREATE INDEX notifications_same_idx ON notifications (recipient_id, block_id, kind, created_at);
CREATE INDEX notifications_unread_idx ON notifications (recipient_id) WHERE read_at IS NULL;
ALTER TABLE notifications ENABLE ROW LEVEL SECURITY;
ALTER TABLE notifications FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON notifications USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE oidc_former_providers (
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    issuer text NOT NULL,
    client_id text NOT NULL,
    client_secret text NOT NULL,
    created_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL,
    CONSTRAINT oidc_former_providers_pkey PRIMARY KEY (org_id),
    CONSTRAINT oidc_former_providers_org_id_fkey
        FOREIGN KEY (org_id) REFERENCES organizations (id) ON DELETE CASCADE
);
CREATE INDEX oidc_former_providers_expires_at_idx ON oidc_former_providers (expires_at);
ALTER TABLE oidc_former_providers ENABLE ROW LEVEL SECURITY;
ALTER TABLE oidc_former_providers FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON oidc_former_providers USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE oidc_providers (
    id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    issuer text NOT NULL,
    client_id text NOT NULL,
    client_secret text NOT NULL,
    auto_join boolean NOT NULL DEFAULT true,
    enabled boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    sso_required boolean NOT NULL DEFAULT false,
    revision bigint NOT NULL DEFAULT 1,
    CONSTRAINT oidc_providers_pkey PRIMARY KEY (id),
    CONSTRAINT oidc_providers_id_org_id_key UNIQUE (id, org_id),
    CONSTRAINT oidc_providers_org_id_fkey
        FOREIGN KEY (org_id) REFERENCES organizations (id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX oidc_providers_org_id_key ON oidc_providers (org_id);
ALTER TABLE oidc_providers ENABLE ROW LEVEL SECURITY;
ALTER TABLE oidc_providers FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON oidc_providers USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE oidc_held_sign_ins (
    held_hash text NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    provider_id uuid NOT NULL,
    revision bigint NOT NULL,
    issuer text NOT NULL,
    subject text NOT NULL,
    email text NOT NULL,
    email_unverified boolean NOT NULL,
    name text NOT NULL,
    preferred_username text NOT NULL,
    created_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL,
    CONSTRAINT oidc_held_sign_ins_pkey PRIMARY KEY (held_hash),
    CONSTRAINT oidc_held_sign_ins_org_id_fkey
        FOREIGN KEY (org_id) REFERENCES organizations (id) ON DELETE CASCADE,
    CONSTRAINT oidc_held_sign_ins_provider_org_fkey
        FOREIGN KEY (org_id, provider_id) REFERENCES oidc_providers (org_id, id)
        ON DELETE CASCADE
);
CREATE INDEX oidc_held_sign_ins_expires_at_idx ON oidc_held_sign_ins (expires_at);
CREATE INDEX oidc_held_sign_ins_org_idx ON oidc_held_sign_ins (org_id);
CREATE INDEX oidc_held_sign_ins_provider_idx ON oidc_held_sign_ins (provider_id);
ALTER TABLE oidc_held_sign_ins ENABLE ROW LEVEL SECURITY;
ALTER TABLE oidc_held_sign_ins FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON oidc_held_sign_ins USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE oidc_login_flows (
    state_hash text NOT NULL,
    browser_hash text NOT NULL,
    nonce text NOT NULL,
    pkce_verifier text NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    provider_id uuid NOT NULL,
    created_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL,
    link_session_id uuid,
    pending_at timestamptz,
    pending_by uuid,
    held_hash text,
    CONSTRAINT oidc_login_flows_pkey PRIMARY KEY (state_hash),
    CONSTRAINT oidc_login_flows_org_id_fkey
        FOREIGN KEY (org_id) REFERENCES organizations (id) ON DELETE CASCADE,
    CONSTRAINT oidc_login_flows_provider_org_fkey
        FOREIGN KEY (org_id, provider_id) REFERENCES oidc_providers (org_id, id)
        ON DELETE CASCADE
);
CREATE INDEX oidc_login_flows_expires_at_idx ON oidc_login_flows (expires_at);
CREATE INDEX oidc_login_flows_org_idx ON oidc_login_flows (org_id);
CREATE INDEX oidc_login_flows_provider_idx ON oidc_login_flows (provider_id);
ALTER TABLE oidc_login_flows ENABLE ROW LEVEL SECURITY;
ALTER TABLE oidc_login_flows FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON oidc_login_flows USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE oidc_pending_providers (
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    provider_id uuid NOT NULL,
    issuer text NOT NULL,
    client_id text NOT NULL,
    client_secret text NOT NULL,
    created_at timestamptz NOT NULL,
    CONSTRAINT oidc_pending_providers_pkey PRIMARY KEY (org_id),
    CONSTRAINT oidc_pending_providers_org_id_fkey
        FOREIGN KEY (org_id) REFERENCES organizations (id) ON DELETE CASCADE,
    CONSTRAINT oidc_pending_providers_provider_org_fkey
        FOREIGN KEY (org_id, provider_id) REFERENCES oidc_providers (org_id, id)
        ON DELETE CASCADE
);
CREATE INDEX oidc_pending_providers_provider_idx ON oidc_pending_providers (provider_id);
ALTER TABLE oidc_pending_providers ENABLE ROW LEVEL SECURITY;
ALTER TABLE oidc_pending_providers FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON oidc_pending_providers USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE org_ai_settings (
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    enabled boolean NOT NULL DEFAULT false,
    provider text NOT NULL DEFAULT 'anthropic',
    model text NOT NULL DEFAULT '',
    api_key_sealed text,
    key_hint text NOT NULL DEFAULT '',
    updated_at timestamptz NOT NULL,
    updated_by uuid,
    CONSTRAINT org_ai_settings_pkey PRIMARY KEY (org_id),
    CONSTRAINT org_ai_settings_provider_check CHECK (provider IN ('anthropic')),
    CONSTRAINT org_ai_settings_org_id_fkey
        FOREIGN KEY (org_id) REFERENCES organizations (id) ON DELETE CASCADE,
    CONSTRAINT org_ai_settings_updated_by_fkey
        FOREIGN KEY (updated_by) REFERENCES users (id) ON DELETE SET NULL
);
CREATE INDEX org_ai_settings_updated_by_idx ON org_ai_settings (updated_by)
    WHERE updated_by IS NOT NULL;
ALTER TABLE org_ai_settings ENABLE ROW LEVEL SECURITY;
ALTER TABLE org_ai_settings FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON org_ai_settings USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE org_geo_settings (
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    enabled boolean NOT NULL DEFAULT false,
    encrypted_api_key text,
    key_hint text NOT NULL DEFAULT '',
    updated_at timestamptz NOT NULL,
    updated_by uuid,
    CONSTRAINT org_geo_settings_pkey PRIMARY KEY (org_id),
    CONSTRAINT org_geo_settings_org_id_fkey
        FOREIGN KEY (org_id) REFERENCES organizations (id) ON DELETE CASCADE,
    CONSTRAINT org_geo_settings_updated_by_fkey
        FOREIGN KEY (updated_by) REFERENCES users (id) ON DELETE SET NULL
);
CREATE INDEX org_geo_settings_updated_by_idx ON org_geo_settings (updated_by)
    WHERE updated_by IS NOT NULL;
ALTER TABLE org_geo_settings ENABLE ROW LEVEL SECURITY;
ALTER TABLE org_geo_settings FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON org_geo_settings USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE organization_members (
    org_id uuid NOT NULL,
    user_id uuid NOT NULL,
    role text NOT NULL,
    created_at timestamptz NOT NULL,
    CONSTRAINT organization_members_pkey PRIMARY KEY (org_id, user_id),
    CONSTRAINT organization_members_role_check CHECK (role IN ('admin', 'member')),
    CONSTRAINT organization_members_org_id_fkey
        FOREIGN KEY (org_id) REFERENCES organizations (id) ON DELETE CASCADE,
    CONSTRAINT organization_members_user_id_fkey
        FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
);
CREATE INDEX organization_members_user_id_idx ON organization_members (user_id);
CREATE TRIGGER organization_members_of_a_space
    BEFORE INSERT OR UPDATE OF org_id, user_id ON organization_members
    FOR EACH ROW EXECUTE FUNCTION spaces_take_their_owner_alone();
ALTER TABLE organization_members ENABLE ROW LEVEL SECURITY;
ALTER TABLE organization_members FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON organization_members USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE password_resets (
    token_hash text NOT NULL,
    user_id uuid NOT NULL,
    expires_at timestamptz NOT NULL,
    CONSTRAINT password_resets_pkey PRIMARY KEY (token_hash),
    CONSTRAINT password_resets_user_id_fkey
        FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
);
CREATE INDEX password_resets_expires_at_idx ON password_resets (expires_at);
CREATE INDEX password_resets_user_id_idx ON password_resets (user_id);

CREATE TABLE public_links (
    container_id uuid NOT NULL,
    enabled boolean NOT NULL,
    token text,
    modified_by uuid,
    updated_at timestamptz NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    CONSTRAINT public_links_pkey PRIMARY KEY (container_id),
    CONSTRAINT public_links_token_key UNIQUE (token),
    CONSTRAINT public_links_container_org_fkey
        FOREIGN KEY (org_id, container_id) REFERENCES containers (org_id, id) ON DELETE CASCADE,
    CONSTRAINT public_links_modified_by_fkey
        FOREIGN KEY (modified_by) REFERENCES users (id) ON DELETE SET NULL
);
CREATE INDEX public_links_modified_by_idx ON public_links (modified_by)
    WHERE modified_by IS NOT NULL;
CREATE TRIGGER public_links_of_no_diary
    BEFORE INSERT OR UPDATE OF org_id, container_id ON public_links
    FOR EACH ROW EXECUTE FUNCTION diaries_have_no_link();
ALTER TABLE public_links ENABLE ROW LEVEL SECURITY;
ALTER TABLE public_links FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON public_links USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE reactions (
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    block_id uuid NOT NULL,
    user_id uuid NOT NULL,
    emoji text NOT NULL,
    created_at timestamptz NOT NULL,
    CONSTRAINT reactions_pkey PRIMARY KEY (block_id, org_id, user_id, emoji),
    CONSTRAINT reactions_emoji_check CHECK (char_length(emoji) >= 1
        AND char_length(emoji) <= 16),
    CONSTRAINT reactions_block_org_fkey
        FOREIGN KEY (org_id, block_id) REFERENCES blocks (org_id, id) ON DELETE CASCADE,
    CONSTRAINT reactions_user_id_fkey
        FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
);
CREATE INDEX reactions_user_id_idx ON reactions (user_id);
ALTER TABLE reactions ENABLE ROW LEVEL SECURITY;
ALTER TABLE reactions FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON reactions USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE search_index_state (
    id smallint NOT NULL,
    name text NOT NULL,
    uuid text NOT NULL,
    version bigint NOT NULL,
    CONSTRAINT search_index_state_pkey PRIMARY KEY (id),
    CONSTRAINT search_index_state_id_check CHECK (id = 1)
);

CREATE TABLE search_outbox (
    scope text NOT NULL,
    id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    seq bigint NOT NULL,
    due_at timestamptz NOT NULL,
    attempts bigint NOT NULL DEFAULT 0,
    CONSTRAINT search_outbox_pkey PRIMARY KEY (org_id, scope, id),
    CONSTRAINT search_outbox_scope_check CHECK (scope IN ('block', 'container'))
) WITH (autovacuum_vacuum_scale_factor = 0.02, autovacuum_analyze_scale_factor = 0.02);
-- In the order the drain reads, as `notification_outbox_due_at_idx` is.
CREATE INDEX search_outbox_due_at_idx ON search_outbox (due_at, scope, id);
ALTER TABLE search_outbox ENABLE ROW LEVEL SECURITY;
ALTER TABLE search_outbox FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON search_outbox USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE sessions (
    id uuid NOT NULL,
    token_hash text NOT NULL,
    user_id uuid NOT NULL,
    created_at timestamptz NOT NULL,
    last_used_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL,
    user_agent text NOT NULL,
    login_provider_id uuid,
    login_org_id uuid,
    login_issuer text,
    login_revision bigint,
    login_subject text,
    password_confirmed_at timestamptz,
    CONSTRAINT sessions_pkey PRIMARY KEY (id),
    CONSTRAINT sessions_login_origin_check CHECK (
        (login_provider_id IS NULL AND login_org_id IS NULL AND login_issuer IS NULL)
        OR (login_provider_id IS NOT NULL AND login_org_id IS NOT NULL AND login_issuer IS NOT NULL)),
    CONSTRAINT sessions_login_revision_check CHECK (login_revision IS NULL
        OR login_issuer IS NOT NULL),
    CONSTRAINT sessions_login_subject_check CHECK (login_subject IS NULL
        OR login_issuer IS NOT NULL),
    CONSTRAINT sessions_user_id_fkey
        FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
) WITH (fillfactor = 90, autovacuum_vacuum_scale_factor = 0.02,
        autovacuum_analyze_scale_factor = 0.02);
CREATE INDEX sessions_login_origin_idx ON sessions (login_org_id, login_issuer)
    WHERE login_issuer IS NOT NULL;
CREATE UNIQUE INDEX sessions_token_hash_key ON sessions (token_hash);
CREATE INDEX sessions_user_id_idx ON sessions (user_id);

CREATE TABLE signups (
    id uuid NOT NULL,
    username text NOT NULL,
    email text NOT NULL,
    display_name text NOT NULL DEFAULT '',
    password_hash text NOT NULL,
    language text NOT NULL DEFAULT '',
    organization_name text,
    invitation_id uuid,
    invitation_org_id uuid,
    token_hash text,
    token_expires_at timestamptz,
    created_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL,
    browser_hash text,
    terms_version text,
    privacy_version text,
    consented_at timestamptz,
    age_confirmed boolean NOT NULL DEFAULT false,
    CONSTRAINT signups_pkey PRIMARY KEY (id),
    CONSTRAINT signups_check CHECK ((organization_name IS NULL) <> (invitation_id IS NULL)),
    CONSTRAINT signups_check1 CHECK ((invitation_id IS NULL) = (invitation_org_id IS NULL)),
    CONSTRAINT signups_check2 CHECK ((token_hash IS NULL) = (token_expires_at IS NULL)),
    CONSTRAINT signups_invitation_org_fkey
        FOREIGN KEY (invitation_org_id, invitation_id) REFERENCES invitations (org_id, id)
        ON DELETE CASCADE
);
CREATE UNIQUE INDEX signups_browser_hash_key ON signups (browser_hash);
CREATE UNIQUE INDEX signups_email_key ON signups (lower(email));
CREATE INDEX signups_expires_at_idx ON signups (expires_at);
CREATE INDEX signups_invitation_idx ON signups (invitation_id, invitation_org_id)
    WHERE invitation_id IS NOT NULL;
CREATE UNIQUE INDEX signups_token_hash_key ON signups (token_hash);
CREATE UNIQUE INDEX signups_username_key ON signups (lower(username));

CREATE TABLE subscriptions (
    block_type text NOT NULL,
    block_id uuid NOT NULL,
    user_id uuid NOT NULL,
    notified_at timestamptz NOT NULL,
    created_at timestamptz NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    CONSTRAINT subscriptions_pkey PRIMARY KEY (block_id, user_id),
    CONSTRAINT subscriptions_block_org_fkey
        FOREIGN KEY (org_id, block_id) REFERENCES blocks (org_id, id) ON DELETE CASCADE,
    CONSTRAINT subscriptions_user_id_fkey
        FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
);
CREATE INDEX subscriptions_user_id_idx ON subscriptions (user_id);
ALTER TABLE subscriptions ENABLE ROW LEVEL SECURITY;
ALTER TABLE subscriptions FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON subscriptions USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE workspace_members (
    workspace_id uuid NOT NULL,
    user_id uuid NOT NULL,
    role text NOT NULL,
    via_org_admin boolean NOT NULL DEFAULT false,
    prior_role text,
    created_at timestamptz NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    prior_container_roles jsonb,
    CONSTRAINT workspace_members_pkey PRIMARY KEY (workspace_id, user_id),
    CONSTRAINT workspace_members_prior_role_check
        CHECK (prior_role IN ('admin', 'member', 'guest')),
    CONSTRAINT workspace_members_role_check CHECK (role IN ('admin', 'member', 'guest')),
    CONSTRAINT workspace_members_user_id_fkey
        FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT workspace_members_workspace_org_fkey
        FOREIGN KEY (org_id, workspace_id) REFERENCES workspaces (org_id, id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX workspace_members_scope_key
    ON workspace_members (workspace_id, user_id, org_id);
CREATE INDEX workspace_members_user_id_idx ON workspace_members (user_id);
CREATE TRIGGER workspace_members_of_a_space
    BEFORE INSERT OR UPDATE OF org_id, user_id ON workspace_members
    FOR EACH ROW EXECUTE FUNCTION spaces_take_their_owner_alone();
ALTER TABLE workspace_members ENABLE ROW LEVEL SECURITY;
ALTER TABLE workspace_members FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON workspace_members USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE team_members (
    team_id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    workspace_id uuid NOT NULL,
    user_id uuid NOT NULL,
    CONSTRAINT team_members_pkey PRIMARY KEY (team_id, user_id, org_id),
    CONSTRAINT team_members_team_org_fkey
        FOREIGN KEY (org_id, team_id, workspace_id) REFERENCES teams (org_id, id, workspace_id)
        ON DELETE CASCADE,
    CONSTRAINT team_members_member_org_fkey
        FOREIGN KEY (org_id, workspace_id, user_id)
        REFERENCES workspace_members (org_id, workspace_id, user_id)
        ON DELETE CASCADE
);
CREATE INDEX team_members_user_idx ON team_members (user_id, workspace_id, org_id);
CREATE INDEX team_members_team_idx ON team_members (team_id, workspace_id, org_id);
ALTER TABLE team_members ENABLE ROW LEVEL SECURITY;
ALTER TABLE team_members FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON team_members USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE time_entries (
    id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    user_id uuid NOT NULL,
    workspace_id uuid,
    container_id uuid,
    block_id uuid,
    target_kind text,
    target_title text,
    kind text NOT NULL,
    started_at timestamptz NOT NULL,
    ended_at timestamptz,
    note text NOT NULL DEFAULT '',
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT time_entries_pkey PRIMARY KEY (id),
    CONSTRAINT time_entries_check CHECK (ended_at IS NULL OR ended_at >= started_at),
    CONSTRAINT time_entries_kind_check CHECK (kind IN ('lecture', 'study', 'work', 'other')),
    CONSTRAINT time_entries_target_kind_check CHECK (target_kind IS NULL OR target_kind IN (
        'card', 'unit', 'board', 'course'))
);
CREATE UNIQUE INDEX time_entries_one_active_per_user ON time_entries (user_id)
    WHERE ended_at IS NULL;
CREATE INDEX time_entries_org_user_started_idx
    ON time_entries (org_id, user_id, started_at DESC);
CREATE INDEX time_entries_user_block_started_idx
    ON time_entries (user_id, block_id, started_at DESC, id DESC) WHERE block_id IS NOT NULL;
CREATE INDEX time_entries_user_container_started_idx
    ON time_entries (user_id, container_id, started_at DESC, id DESC) WHERE container_id IS NOT NULL;
CREATE INDEX time_entries_user_started_idx ON time_entries (user_id, started_at DESC, id DESC);
ALTER TABLE time_entries ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_entries FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON time_entries USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE trip_settings (
    container_id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    start_date text,
    end_date text,
    home_currency text NOT NULL DEFAULT 'KRW',
    default_trip_currency text NOT NULL DEFAULT 'USD',
    exchange_rates_json jsonb NOT NULL DEFAULT '{}',
    principles_json jsonb NOT NULL DEFAULT '[]',
    allow_external_geo boolean NOT NULL DEFAULT false,
    share_hide_expenses boolean NOT NULL DEFAULT false,
    share_hide_sensitive_notes boolean NOT NULL DEFAULT true,
    updated_at timestamptz NOT NULL,
    CONSTRAINT trip_settings_pkey PRIMARY KEY (container_id, org_id),
    CONSTRAINT trip_settings_container_org_fkey
        FOREIGN KEY (org_id, container_id) REFERENCES containers (org_id, id) ON DELETE CASCADE
);
ALTER TABLE trip_settings ENABLE ROW LEVEL SECURITY;
ALTER TABLE trip_settings FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON trip_settings USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE trip_travelers (
    id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    container_id uuid NOT NULL,
    sort_order bigint NOT NULL DEFAULT 0,
    name text NOT NULL,
    user_id uuid,
    role text NOT NULL DEFAULT '',
    active_from text,
    active_until text,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT trip_travelers_pkey PRIMARY KEY (org_id, id),
    CONSTRAINT trip_travelers_container_org_fkey
        FOREIGN KEY (org_id, container_id) REFERENCES containers (org_id, id) ON DELETE CASCADE,
    CONSTRAINT trip_travelers_user_id_fkey
        FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE SET NULL
);
CREATE INDEX trip_travelers_container_idx
    ON trip_travelers (container_id, sort_order, id);
CREATE INDEX trip_travelers_user_id_idx
    ON trip_travelers (user_id) WHERE user_id IS NOT NULL;
ALTER TABLE trip_travelers ENABLE ROW LEVEL SECURITY;
ALTER TABLE trip_travelers FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON trip_travelers USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE trip_stops (
    id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    container_id uuid NOT NULL,
    day_date text NOT NULL,
    sort_order bigint NOT NULL DEFAULT 0,
    title text NOT NULL,
    place_name text NOT NULL DEFAULT '',
    maps_url text NOT NULL DEFAULT '',
    arrive_time text,
    depart_time text,
    open_hours text NOT NULL DEFAULT '',
    reservation_time text,
    transit_mode text NOT NULL DEFAULT 'none',
    transit_minutes bigint,
    distance_km double precision,
    route_text text NOT NULL DEFAULT '',
    transit_maps_url text NOT NULL DEFAULT '',
    route_polyline text,
    lat double precision,
    lng double precision,
    formatted_address text NOT NULL DEFAULT '',
    google_place_id text,
    country_code text,
    iana_tz text,
    elevation_m bigint,
    parking text NOT NULL DEFAULT '',
    meal_note text NOT NULL DEFAULT '',
    tips_note text NOT NULL DEFAULT '',
    gas_note text NOT NULL DEFAULT '',
    weather_note text NOT NULL DEFAULT '',
    weather_url text NOT NULL DEFAULT '',
    file_ids_json jsonb NOT NULL DEFAULT '[]',
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT trip_stops_pkey PRIMARY KEY (org_id, id),
    CONSTRAINT trip_stops_transit_mode_check
        CHECK (transit_mode IN ('drive', 'walk', 'transit', 'flight', 'ferry', 'none')),
    CONSTRAINT trip_stops_transit_minutes_check
        CHECK (transit_minutes IS NULL OR transit_minutes >= 0),
    CONSTRAINT trip_stops_distance_km_check
        CHECK (distance_km IS NULL OR distance_km >= 0),
    CONSTRAINT trip_stops_lat_check CHECK (lat IS NULL OR (lat >= -90 AND lat <= 90)),
    CONSTRAINT trip_stops_lng_check CHECK (lng IS NULL OR (lng >= -180 AND lng <= 180)),
    CONSTRAINT trip_stops_coords_pair_check CHECK ((lat IS NULL) = (lng IS NULL)),
    CONSTRAINT trip_stops_container_org_fkey
        FOREIGN KEY (org_id, container_id) REFERENCES containers (org_id, id) ON DELETE CASCADE
);
CREATE INDEX trip_stops_container_day_idx
    ON trip_stops (container_id, day_date, sort_order, id);
ALTER TABLE trip_stops ENABLE ROW LEVEL SECURITY;
ALTER TABLE trip_stops FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON trip_stops USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE trip_wishlist (
    id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    container_id uuid NOT NULL,
    category text NOT NULL DEFAULT 'other',
    region text NOT NULL DEFAULT '',
    title text NOT NULL,
    maps_url text NOT NULL DEFAULT '',
    lat double precision,
    lng double precision,
    formatted_address text,
    google_place_id text,
    country_code text,
    notes text NOT NULL DEFAULT '',
    sort_order bigint NOT NULL DEFAULT 0,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT trip_wishlist_pkey PRIMARY KEY (org_id, id),
    CONSTRAINT trip_wishlist_category_check
        CHECK (category IN ('restaurant', 'attraction', 'indoor_backup', 'cafe', 'other')),
    CONSTRAINT trip_wishlist_lat_check CHECK (lat IS NULL OR (lat >= -90 AND lat <= 90)),
    CONSTRAINT trip_wishlist_lng_check CHECK (lng IS NULL OR (lng >= -180 AND lng <= 180)),
    CONSTRAINT trip_wishlist_coords_pair_check CHECK ((lat IS NULL) = (lng IS NULL)),
    CONSTRAINT trip_wishlist_container_org_fkey
        FOREIGN KEY (org_id, container_id) REFERENCES containers (org_id, id) ON DELETE CASCADE
);
CREATE INDEX trip_wishlist_container_idx
    ON trip_wishlist (container_id, sort_order, id);
ALTER TABLE trip_wishlist ENABLE ROW LEVEL SECURITY;
ALTER TABLE trip_wishlist FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON trip_wishlist USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE trip_bookings (
    id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    container_id uuid NOT NULL,
    booking_kind text NOT NULL DEFAULT 'lodging',
    provider text NOT NULL,
    code_or_flight_no text NOT NULL DEFAULT '',
    confirmation_no text NOT NULL DEFAULT '',
    start_at text NOT NULL DEFAULT '',
    end_at text NOT NULL DEFAULT '',
    origin_or_region text NOT NULL DEFAULT '',
    destination_or_address text NOT NULL DEFAULT '',
    lat double precision,
    lng double precision,
    google_place_id text,
    country_code text,
    terminal_or_room text NOT NULL DEFAULT '',
    baggage_note text NOT NULL DEFAULT '',
    guests_or_drivers text NOT NULL DEFAULT '',
    total_cost_minor bigint,
    currency text NOT NULL DEFAULT '',
    free_cancel_until text,
    policy_note text NOT NULL DEFAULT '',
    file_ids_json jsonb NOT NULL DEFAULT '[]',
    sort_order bigint NOT NULL DEFAULT 0,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT trip_bookings_pkey PRIMARY KEY (org_id, id),
    CONSTRAINT trip_bookings_kind_check
        CHECK (booking_kind IN ('flight', 'rental_car', 'lodging', 'transit_or_pass')),
    CONSTRAINT trip_bookings_cost_check
        CHECK (total_cost_minor IS NULL
            OR (total_cost_minor >= 0 AND total_cost_minor <= 1000000000000000)),
    CONSTRAINT trip_bookings_lat_check CHECK (lat IS NULL OR (lat >= -90 AND lat <= 90)),
    CONSTRAINT trip_bookings_lng_check CHECK (lng IS NULL OR (lng >= -180 AND lng <= 180)),
    CONSTRAINT trip_bookings_coords_pair_check CHECK ((lat IS NULL) = (lng IS NULL)),
    CONSTRAINT trip_bookings_container_org_fkey
        FOREIGN KEY (org_id, container_id) REFERENCES containers (org_id, id) ON DELETE CASCADE
);
CREATE INDEX trip_bookings_container_idx
    ON trip_bookings (container_id, start_at, sort_order, id);
CREATE INDEX trip_bookings_cancel_idx
    ON trip_bookings (container_id, free_cancel_until) WHERE free_cancel_until IS NOT NULL;
ALTER TABLE trip_bookings ENABLE ROW LEVEL SECURITY;
ALTER TABLE trip_bookings FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON trip_bookings USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE trip_expenses (
    id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    container_id uuid NOT NULL,
    expense_date text NOT NULL,
    category text NOT NULL DEFAULT 'other',
    title text NOT NULL,
    paid_by_traveler_id uuid,
    amount_minor bigint NOT NULL,
    currency text NOT NULL,
    split_mode text NOT NULL DEFAULT 'all_active_on_date',
    notes text NOT NULL DEFAULT '',
    file_ids_json jsonb NOT NULL DEFAULT '[]',
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT trip_expenses_pkey PRIMARY KEY (org_id, id),
    CONSTRAINT trip_expenses_category_check
        CHECK (category IN ('lodging', 'transport', 'food', 'tickets', 'shopping', 'insurance', 'other')),
    CONSTRAINT trip_expenses_amount_check
        CHECK (amount_minor >= 0 AND amount_minor <= 1000000000000000),
    CONSTRAINT trip_expenses_split_mode_check
        CHECK (split_mode IN ('all_active_on_date', 'equal_selected', 'exact_amounts')),
    CONSTRAINT trip_expenses_container_org_fkey
        FOREIGN KEY (org_id, container_id) REFERENCES containers (org_id, id) ON DELETE CASCADE,
    CONSTRAINT trip_expenses_payer_org_fkey
        FOREIGN KEY (org_id, paid_by_traveler_id) REFERENCES trip_travelers (org_id, id)
        ON DELETE SET NULL (paid_by_traveler_id)
);
CREATE INDEX trip_expenses_container_idx
    ON trip_expenses (container_id, expense_date, created_at, id);
CREATE INDEX trip_expenses_payer_idx
    ON trip_expenses (org_id, paid_by_traveler_id) WHERE paid_by_traveler_id IS NOT NULL;
ALTER TABLE trip_expenses ENABLE ROW LEVEL SECURITY;
ALTER TABLE trip_expenses FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON trip_expenses USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE trip_expense_splits (
    expense_id uuid NOT NULL,
    traveler_id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    container_id uuid NOT NULL,
    share_minor bigint NOT NULL DEFAULT 0,
    weight bigint NOT NULL DEFAULT 1,
    CONSTRAINT trip_expense_splits_pkey PRIMARY KEY (org_id, expense_id, traveler_id),
    CONSTRAINT trip_expense_splits_share_check
        CHECK (share_minor >= 0 AND share_minor <= 1000000000000000),
    CONSTRAINT trip_expense_splits_weight_check CHECK (weight >= 1),
    CONSTRAINT trip_expense_splits_container_org_fkey
        FOREIGN KEY (org_id, container_id) REFERENCES containers (org_id, id) ON DELETE CASCADE,
    CONSTRAINT trip_expense_splits_expense_org_fkey
        FOREIGN KEY (org_id, expense_id) REFERENCES trip_expenses (org_id, id) ON DELETE CASCADE,
    CONSTRAINT trip_expense_splits_traveler_org_fkey
        FOREIGN KEY (org_id, traveler_id) REFERENCES trip_travelers (org_id, id) ON DELETE CASCADE
);
CREATE INDEX trip_expense_splits_container_idx ON trip_expense_splits (container_id);
CREATE INDEX trip_expense_splits_traveler_idx ON trip_expense_splits (org_id, traveler_id);
ALTER TABLE trip_expense_splits ENABLE ROW LEVEL SECURITY;
ALTER TABLE trip_expense_splits FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON trip_expense_splits USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE trip_tasks (
    id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    container_id uuid NOT NULL,
    title text NOT NULL,
    category text NOT NULL DEFAULT '',
    due_date text,
    assignee_traveler_id uuid,
    done boolean NOT NULL DEFAULT false,
    notes text NOT NULL DEFAULT '',
    sort_order bigint NOT NULL DEFAULT 0,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT trip_tasks_pkey PRIMARY KEY (org_id, id),
    CONSTRAINT trip_tasks_container_org_fkey
        FOREIGN KEY (org_id, container_id) REFERENCES containers (org_id, id) ON DELETE CASCADE,
    CONSTRAINT trip_tasks_assignee_org_fkey
        FOREIGN KEY (org_id, assignee_traveler_id) REFERENCES trip_travelers (org_id, id)
        ON DELETE SET NULL (assignee_traveler_id)
);
CREATE INDEX trip_tasks_container_idx
    ON trip_tasks (container_id, done, sort_order, id);
CREATE INDEX trip_tasks_assignee_idx
    ON trip_tasks (org_id, assignee_traveler_id) WHERE assignee_traveler_id IS NOT NULL;
ALTER TABLE trip_tasks ENABLE ROW LEVEL SECURITY;
ALTER TABLE trip_tasks FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON trip_tasks USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE trip_packing_items (
    id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    container_id uuid NOT NULL,
    title text NOT NULL,
    category text NOT NULL DEFAULT '',
    scope text NOT NULL DEFAULT 'shared',
    assignee_traveler_id uuid,
    quantity bigint NOT NULL DEFAULT 1,
    packed boolean NOT NULL DEFAULT false,
    notes text NOT NULL DEFAULT '',
    sort_order bigint NOT NULL DEFAULT 0,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT trip_packing_items_pkey PRIMARY KEY (org_id, id),
    CONSTRAINT trip_packing_items_scope_check CHECK (scope IN ('shared', 'personal')),
    CONSTRAINT trip_packing_items_quantity_check CHECK (quantity >= 1),
    CONSTRAINT trip_packing_items_container_org_fkey
        FOREIGN KEY (org_id, container_id) REFERENCES containers (org_id, id) ON DELETE CASCADE,
    CONSTRAINT trip_packing_items_assignee_org_fkey
        FOREIGN KEY (org_id, assignee_traveler_id) REFERENCES trip_travelers (org_id, id)
        ON DELETE SET NULL (assignee_traveler_id)
);
CREATE INDEX trip_packing_items_container_idx
    ON trip_packing_items (container_id, scope, sort_order, id);
CREATE INDEX trip_packing_items_assignee_idx
    ON trip_packing_items (org_id, assignee_traveler_id) WHERE assignee_traveler_id IS NOT NULL;
ALTER TABLE trip_packing_items ENABLE ROW LEVEL SECURITY;
ALTER TABLE trip_packing_items FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON trip_packing_items USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE trip_contacts (
    id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    container_id uuid NOT NULL,
    name text NOT NULL,
    role_or_label text NOT NULL DEFAULT '',
    phone text NOT NULL DEFAULT '',
    email text NOT NULL DEFAULT '',
    address text NOT NULL DEFAULT '',
    notes text NOT NULL DEFAULT '',
    needs_input boolean NOT NULL DEFAULT false,
    sort_order bigint NOT NULL DEFAULT 0,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT trip_contacts_pkey PRIMARY KEY (org_id, id),
    CONSTRAINT trip_contacts_container_org_fkey
        FOREIGN KEY (org_id, container_id) REFERENCES containers (org_id, id) ON DELETE CASCADE
);
CREATE INDEX trip_contacts_container_idx
    ON trip_contacts (container_id, needs_input, sort_order, id);
ALTER TABLE trip_contacts ENABLE ROW LEVEL SECURITY;
ALTER TABLE trip_contacts FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON trip_contacts USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE unit_notes (
    id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    unit_id uuid NOT NULL,
    container_id uuid NOT NULL,
    user_id uuid NOT NULL,
    kind text NOT NULL,
    content text NOT NULL,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT unit_notes_pkey PRIMARY KEY (org_id, id),
    CONSTRAINT unit_notes_kind_check CHECK (kind IN ('question', 'mistake', 'review'))
);
CREATE INDEX unit_notes_container_user_unit_created_idx
    ON unit_notes (org_id, container_id, user_id, unit_id, created_at DESC);
CREATE INDEX unit_notes_user_idx ON unit_notes (user_id);
CREATE TRIGGER unit_notes_course_of_its_organization
    BEFORE INSERT OR UPDATE OF container_id, org_id ON unit_notes
    FOR EACH ROW EXECUTE FUNCTION course_child_of_its_course();
ALTER TABLE unit_notes ENABLE ROW LEVEL SECURITY;
ALTER TABLE unit_notes FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON unit_notes USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE unit_progress (
    unit_id uuid NOT NULL,
    container_id uuid NOT NULL,
    user_id uuid NOT NULL,
    completed_at timestamptz,
    planned_date text,
    last_position text,
    updated_at timestamptz NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    CONSTRAINT unit_progress_pkey PRIMARY KEY (unit_id, org_id, user_id)
);
CREATE INDEX unit_progress_container_completed_idx
    ON unit_progress (org_id, container_id, completed_at);
CREATE INDEX unit_progress_container_user_idx ON unit_progress (org_id, container_id, user_id);
CREATE INDEX unit_progress_user_idx ON unit_progress (user_id);
CREATE TRIGGER unit_progress_course_of_its_organization
    BEFORE INSERT OR UPDATE OF container_id, org_id ON unit_progress
    FOR EACH ROW EXECUTE FUNCTION course_child_of_its_course();
ALTER TABLE unit_progress ENABLE ROW LEVEL SECURITY;
ALTER TABLE unit_progress FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON unit_progress USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE unit_reviews (
    id uuid NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    unit_id uuid NOT NULL,
    container_id uuid NOT NULL,
    user_id uuid NOT NULL,
    scheduled_date text NOT NULL,
    completed_at timestamptz,
    interval_days integer NOT NULL,
    notified_at timestamptz,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT unit_reviews_pkey PRIMARY KEY (org_id, id),
    CONSTRAINT unit_reviews_interval_days_check CHECK (interval_days >= 1
        AND interval_days <= 3650)
);
CREATE INDEX unit_reviews_container_user_unit_idx
    ON unit_reviews (org_id, container_id, user_id, unit_id);
CREATE INDEX unit_reviews_due_notify_idx ON unit_reviews (scheduled_date, created_at, id)
    WHERE completed_at IS NULL AND notified_at IS NULL;
CREATE INDEX unit_reviews_user_idx ON unit_reviews (user_id);
CREATE INDEX unit_reviews_user_scheduled_idx ON unit_reviews (org_id, user_id, scheduled_date);
CREATE TRIGGER unit_reviews_course_of_its_organization
    BEFORE INSERT OR UPDATE OF container_id, org_id ON unit_reviews
    FOR EACH ROW EXECUTE FUNCTION course_child_of_its_course();
ALTER TABLE unit_reviews ENABLE ROW LEVEL SECURITY;
ALTER TABLE unit_reviews FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON unit_reviews USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE uploads (
    id uuid NOT NULL,
    user_id uuid NOT NULL,
    container_id uuid NOT NULL,
    name text NOT NULL,
    size bigint NOT NULL,
    content_type text NOT NULL,
    part_size bigint NOT NULL,
    created_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL,
    closed_at timestamptz,
    multipart_id text NOT NULL,
    path text NOT NULL DEFAULT '',
    purpose text NOT NULL DEFAULT 'file',
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    CONSTRAINT uploads_pkey PRIMARY KEY (id),
    CONSTRAINT uploads_id_org_id_key UNIQUE (id, org_id),
    CONSTRAINT uploads_user_id_fkey
        FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
);
CREATE INDEX uploads_expires_at_idx ON uploads (expires_at);
CREATE INDEX uploads_path_idx ON uploads (path);
CREATE INDEX uploads_user_id_idx ON uploads (user_id);
CREATE TRIGGER uploads_target_of_its_organization
    BEFORE INSERT OR UPDATE OF container_id, purpose, org_id ON uploads
    FOR EACH ROW EXECUTE FUNCTION uploads_target_of_its_organization();
ALTER TABLE uploads ENABLE ROW LEVEL SECURITY;
ALTER TABLE uploads FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON uploads USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE upload_parts (
    upload_id uuid NOT NULL,
    number bigint NOT NULL,
    size bigint NOT NULL,
    part_id text NOT NULL,
    org_id uuid NOT NULL DEFAULT (NULLIF(current_setting('fvoci.org', true), ''))::uuid,
    CONSTRAINT upload_parts_pkey PRIMARY KEY (upload_id, number),
    CONSTRAINT upload_parts_upload_org_fkey
        FOREIGN KEY (org_id, upload_id) REFERENCES uploads (org_id, id) ON DELETE CASCADE
);
ALTER TABLE upload_parts ENABLE ROW LEVEL SECURITY;
ALTER TABLE upload_parts FORCE ROW LEVEL SECURITY;
CREATE POLICY org_wall ON upload_parts USING (
    org_id = (SELECT (NULLIF(current_setting('fvoci.org', true), ''))::uuid)
    OR (SELECT current_setting('fvoci.system', true)) = 'on');

CREATE TABLE user_client_state (
    user_id uuid NOT NULL,
    key text NOT NULL,
    value text NOT NULL,
    CONSTRAINT user_client_state_pkey PRIMARY KEY (user_id, key),
    CONSTRAINT user_client_state_user_id_fkey
        FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
);

CREATE TABLE user_identities (
    issuer text NOT NULL,
    subject text NOT NULL,
    user_id uuid NOT NULL,
    email text NOT NULL,
    created_at timestamptz NOT NULL,
    org_name text,
    CONSTRAINT user_identities_pkey PRIMARY KEY (issuer, subject),
    CONSTRAINT user_identities_user_id_fkey
        FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
);
CREATE INDEX user_identities_user_id_idx ON user_identities (user_id);

CREATE TABLE user_settings (
    user_id uuid NOT NULL,
    language text NOT NULL DEFAULT 'auto',
    theme text NOT NULL DEFAULT 'auto',
    density text NOT NULL DEFAULT 'auto',
    card_open text NOT NULL DEFAULT 'center',
    haptics boolean NOT NULL DEFAULT true,
    week_start text NOT NULL DEFAULT 'auto',
    hour_cycle text NOT NULL DEFAULT 'auto',
    time_zone text NOT NULL DEFAULT 'auto',
    notify_mentions boolean NOT NULL DEFAULT true,
    notify_assignments boolean NOT NULL DEFAULT true,
    notify_comments boolean NOT NULL DEFAULT true,
    notify_reviews boolean NOT NULL DEFAULT true,
    notify_meetings boolean NOT NULL DEFAULT true,
    notify_due boolean NOT NULL DEFAULT true,
    CONSTRAINT user_settings_pkey PRIMARY KEY (user_id),
    CONSTRAINT user_settings_card_open_check CHECK (card_open IN ('center', 'side', 'full')),
    CONSTRAINT user_settings_density_check
        CHECK (density IN ('auto', 'compact', 'comfortable')),
    CONSTRAINT user_settings_hour_cycle_check CHECK (hour_cycle IN ('auto', 'h12', 'h23')),
    CONSTRAINT user_settings_theme_check CHECK (theme IN ('auto', 'light', 'dark')),
    CONSTRAINT user_settings_week_start_check CHECK (week_start IN (
        'auto', 'sunday', 'monday', 'saturday')),
    CONSTRAINT user_settings_user_id_fkey
        FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
);

CREATE TABLE operator_audit_log (
    id uuid NOT NULL,
    actor_user_id uuid,
    actor_channel text NOT NULL,
    client_ip text NOT NULL DEFAULT '',
    user_agent text NOT NULL DEFAULT '',
    action text NOT NULL,
    subject_user_id uuid,
    target_org_id uuid,
    reason text NOT NULL,
    outcome text NOT NULL,
    detail jsonb NOT NULL DEFAULT '{}',
    created_at timestamptz NOT NULL,
    inspected_at timestamptz,
    inspected_by uuid,
    CONSTRAINT operator_audit_log_pkey PRIMARY KEY (id),
    CONSTRAINT operator_audit_log_actor_channel_check
        CHECK (actor_channel IN ('web_admin', 'unix_socket')),
    CONSTRAINT operator_audit_log_reason_check CHECK (length(btrim(reason)) > 0),
    CONSTRAINT operator_audit_log_outcome_check
        CHECK (outcome IN ('succeeded', 'refused', 'failed')),
    CONSTRAINT operator_audit_log_inspected_check
        CHECK ((inspected_at IS NULL) = (inspected_by IS NULL)),
    CONSTRAINT operator_audit_log_actor_user_id_fkey
        FOREIGN KEY (actor_user_id) REFERENCES users (id) ON DELETE RESTRICT,
    CONSTRAINT operator_audit_log_inspected_by_fkey
        FOREIGN KEY (inspected_by) REFERENCES users (id) ON DELETE RESTRICT
);
CREATE INDEX operator_audit_log_created_at_idx ON operator_audit_log (created_at DESC, id DESC);
CREATE INDEX operator_audit_log_subject_user_idx ON operator_audit_log (subject_user_id, created_at)
    WHERE subject_user_id IS NOT NULL;
CREATE INDEX operator_audit_log_actor_user_idx ON operator_audit_log (actor_user_id)
    WHERE actor_user_id IS NOT NULL;
CREATE INDEX operator_audit_log_inspected_by_idx ON operator_audit_log (inspected_by)
    WHERE inspected_by IS NOT NULL;
CREATE INDEX operator_audit_log_uninspected_idx ON operator_audit_log (created_at)
    WHERE inspected_at IS NULL;
CREATE TRIGGER operator_audit_log_is_kept
    BEFORE DELETE OR UPDATE ON operator_audit_log
    FOR EACH ROW EXECUTE FUNCTION operator_audit_log_is_kept();

CREATE TABLE admin_privilege_log (
    id uuid NOT NULL,
    actor_user_id uuid,
    actor_channel text NOT NULL,
    target_user_id uuid NOT NULL,
    granted boolean NOT NULL,
    reason text NOT NULL,
    client_ip text NOT NULL DEFAULT '',
    created_at timestamptz NOT NULL,
    CONSTRAINT admin_privilege_log_pkey PRIMARY KEY (id),
    CONSTRAINT admin_privilege_log_actor_channel_check
        CHECK (actor_channel IN ('bootstrap', 'web_admin', 'unix_socket', 'erasure')),
    CONSTRAINT admin_privilege_log_reason_check CHECK (length(btrim(reason)) > 0),
    CONSTRAINT admin_privilege_log_actor_user_id_fkey
        FOREIGN KEY (actor_user_id) REFERENCES users (id) ON DELETE RESTRICT
);
CREATE INDEX admin_privilege_log_created_at_idx ON admin_privilege_log (created_at DESC, id DESC);
CREATE INDEX admin_privilege_log_target_user_idx ON admin_privilege_log (target_user_id, created_at);
CREATE INDEX admin_privilege_log_actor_user_idx ON admin_privilege_log (actor_user_id)
    WHERE actor_user_id IS NOT NULL;
CREATE TRIGGER admin_privilege_log_is_kept
    BEFORE DELETE OR UPDATE ON admin_privilege_log
    FOR EACH ROW EXECUTE FUNCTION admin_privilege_log_is_kept();

CREATE TABLE privacy_destruction_log (
    id uuid NOT NULL,
    subject_ref text NOT NULL,
    kind text NOT NULL,
    actor_channel text NOT NULL,
    actor_user_id uuid,
    reason text NOT NULL,
    destroyed_items jsonb NOT NULL,
    created_at timestamptz NOT NULL,
    CONSTRAINT privacy_destruction_log_pkey PRIMARY KEY (id),
    CONSTRAINT privacy_destruction_log_subject_ref_check CHECK (length(btrim(subject_ref)) > 0),
    CONSTRAINT privacy_destruction_log_kind_check
        CHECK (kind IN ('account_erased_grace', 'account_erased_operator', 'expired_signup_purged')),
    CONSTRAINT privacy_destruction_log_actor_channel_check
        CHECK (actor_channel IN ('housekeeping', 'web_admin', 'unix_socket')),
    CONSTRAINT privacy_destruction_log_reason_check
        CHECK (reason IN ('grace_period_expired', 'operator_erasure', 'expired_signup_purged')),
    CONSTRAINT privacy_destruction_log_actor_user_id_fkey
        FOREIGN KEY (actor_user_id) REFERENCES users (id) ON DELETE RESTRICT
);
CREATE INDEX privacy_destruction_log_created_at_idx
    ON privacy_destruction_log (created_at DESC, id DESC);
CREATE INDEX privacy_destruction_log_actor_user_idx ON privacy_destruction_log (actor_user_id)
    WHERE actor_user_id IS NOT NULL;
CREATE TRIGGER privacy_destruction_log_is_kept
    BEFORE DELETE OR UPDATE ON privacy_destruction_log
    FOR EACH ROW EXECUTE FUNCTION privacy_destruction_log_is_kept();

CREATE TABLE user_consent_log (
    id uuid NOT NULL,
    user_id uuid NOT NULL,
    terms_version text NOT NULL DEFAULT '',
    privacy_version text NOT NULL DEFAULT '',
    age_confirmed boolean NOT NULL,
    source text NOT NULL,
    created_at timestamptz NOT NULL,
    CONSTRAINT user_consent_log_pkey PRIMARY KEY (id),
    CONSTRAINT user_consent_log_source_check
        CHECK (source IN ('signup', 'invite_accept', 'reconsent')),
    CONSTRAINT user_consent_log_user_id_fkey
        FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
);
CREATE INDEX user_consent_log_user_created_idx
    ON user_consent_log (user_id, created_at DESC, id DESC);
CREATE TRIGGER user_consent_log_is_kept
    BEFORE DELETE OR UPDATE ON user_consent_log
    FOR EACH ROW EXECUTE FUNCTION user_consent_log_is_kept();

CREATE TABLE user_privacy_notice_log (
    id uuid NOT NULL,
    user_id uuid,
    subject_ref text,
    notice_year smallint NOT NULL,
    policy_version text NOT NULL DEFAULT '',
    claimed_at timestamptz NOT NULL,
    delivered_at timestamptz,
    refused_at timestamptz,
    CONSTRAINT user_privacy_notice_log_pkey PRIMARY KEY (id),
    CONSTRAINT user_privacy_notice_log_outcome_check
        CHECK (delivered_at IS NULL OR refused_at IS NULL),
    CONSTRAINT user_privacy_notice_log_user_year_key UNIQUE (user_id, notice_year),
    CONSTRAINT user_privacy_notice_log_subject_check
        CHECK ((user_id IS NULL) = (subject_ref IS NOT NULL)),
    CONSTRAINT user_privacy_notice_log_subject_ref_check
        CHECK (subject_ref IS NULL OR length(btrim(subject_ref)) > 0),
    CONSTRAINT user_privacy_notice_log_notice_year_check
        CHECK (notice_year BETWEEN 2000 AND 9999),
    CONSTRAINT user_privacy_notice_log_user_id_fkey
        FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
);
CREATE TRIGGER user_privacy_notice_log_is_kept
    BEFORE DELETE OR UPDATE ON user_privacy_notice_log
    FOR EACH ROW EXECUTE FUNCTION user_privacy_notice_log_is_kept();

INSERT INTO instance (id, bootstrapped) VALUES (1, FALSE);
INSERT INTO organizations (id, name, is_system, default_workspace_id, settings, created_at,
                           updated_at)
    VALUES ('00000000-0000-7000-8000-00000000a000', '', TRUE,
            '00000000-0000-7000-8000-00000000a001', '{}', to_timestamp(0), to_timestamp(0));
INSERT INTO workspaces (id, settings, created_at, updated_at, org_id, name, is_system)
    VALUES ('00000000-0000-7000-8000-00000000a001', '{}', to_timestamp(0), to_timestamp(0),
            '00000000-0000-7000-8000-00000000a000', '', TRUE);

ALTER TABLE organizations ADD CONSTRAINT organizations_default_workspace_org_fkey
    FOREIGN KEY (id, default_workspace_id) REFERENCES workspaces (org_id, id);

-- The addresses outgoing mail is not sent to: one a provider reported bounced for good
-- or was complained of, one that bounced for a while too often, or one the operator put
-- here. No address is kept as text: `address_digest` is HMAC-SHA-256, under a key
-- derived from the server's secret key, of the address trimmed and in lower case, in
-- hexadecimal. The table tells whether an address it is asked about is here, and
-- nothing of the addresses to whoever reads it without that key. The operator lifts a
-- suppression by deleting its row.
CREATE TABLE mail_suppressions (
    id uuid NOT NULL,
    address_digest text NOT NULL,
    reason text NOT NULL,
    source text NOT NULL,
    first_seen_at timestamptz NOT NULL,
    last_seen_at timestamptz NOT NULL,
    suppressed_at timestamptz NOT NULL,
    event_count bigint NOT NULL,
    CONSTRAINT mail_suppressions_pkey PRIMARY KEY (id),
    CONSTRAINT mail_suppressions_address_digest_key UNIQUE (address_digest),
    CONSTRAINT mail_suppressions_address_digest_check
        CHECK (address_digest ~ '^[0-9a-f]{64}$'),
    CONSTRAINT mail_suppressions_reason_check
        CHECK (reason IN ('hard_bounce', 'complaint', 'manual', 'soft_bounce_threshold')),
    CONSTRAINT mail_suppressions_source_check
        CHECK (source IN ('ses', 'oci', 'cloudflare', 'relay', 'operator')),
    CONSTRAINT mail_suppressions_event_count_check CHECK (event_count > 0),
    CONSTRAINT mail_suppressions_seen_check CHECK (first_seen_at <= last_seen_at)
);
CREATE INDEX mail_suppressions_suppressed_at_idx
    ON mail_suppressions (suppressed_at DESC, id DESC);

-- The bounces for a while (a full mailbox, a receiving server that was down) of an
-- address that is not suppressed, counted within a window that starts at the first of
-- them: past `mail_soft_bounce_threshold` within it, the address is suppressed and its
-- count goes. A window that ended is started again by the next bounce, and forgotten by
-- the housekeeping.
CREATE TABLE mail_soft_bounces (
    address_digest text NOT NULL,
    source text NOT NULL,
    window_started_at timestamptz NOT NULL,
    last_bounced_at timestamptz NOT NULL,
    bounce_count bigint NOT NULL,
    CONSTRAINT mail_soft_bounces_pkey PRIMARY KEY (address_digest),
    CONSTRAINT mail_soft_bounces_address_digest_check
        CHECK (address_digest ~ '^[0-9a-f]{64}$'),
    CONSTRAINT mail_soft_bounces_source_check
        CHECK (source IN ('ses', 'oci', 'cloudflare', 'relay')),
    CONSTRAINT mail_soft_bounces_bounce_count_check CHECK (bounce_count > 0),
    CONSTRAINT mail_soft_bounces_window_check CHECK (window_started_at <= last_bounced_at)
);
CREATE INDEX mail_soft_bounces_window_started_at_idx ON mail_soft_bounces (window_started_at);

-- The events of the providers taken, by the identifier their source gave them: an event
-- delivered again (a retry of SNS, a relay's second attempt) changes nothing. Kept 30
-- days, past any provider's retries, then forgotten by the housekeeping.
CREATE TABLE mail_events (
    source text NOT NULL,
    event_id text NOT NULL,
    received_at timestamptz NOT NULL,
    CONSTRAINT mail_events_pkey PRIMARY KEY (source, event_id),
    CONSTRAINT mail_events_source_check CHECK (source IN ('ses', 'oci', 'cloudflare', 'relay')),
    CONSTRAINT mail_events_event_id_check
        CHECK (length(event_id) BETWEEN 1 AND 200 AND event_id !~ '[[:cntrl:]]')
) WITH (autovacuum_vacuum_scale_factor = 0.02, autovacuum_analyze_scale_factor = 0.02);
CREATE INDEX mail_events_received_at_idx ON mail_events (received_at);

-- The record of the migrations is read, never written, by every role but its owner, the
-- one that migrates: a server broken into does not make the schema read as another
-- build's. The migrator made the record before this file, so a role the owner's default
-- privileges give the tables to (the role fvoci of docker/compose.yaml) was given it as
-- well; that is taken back here, whoever the role is, in the transaction that records
-- this file.
DO $$
DECLARE
    migrations regclass := to_regclass(format('%I._sqlx_migrations', current_schema()));
    grantee text;
BEGIN
    FOR grantee IN
        SELECT DISTINCT CASE WHEN a.grantee = 0 THEN 'PUBLIC' ELSE quote_ident(r.rolname) END
        FROM pg_class AS c
        CROSS JOIN LATERAL aclexplode(c.relacl) AS a
        LEFT JOIN pg_roles AS r ON r.oid = a.grantee
        WHERE c.oid = migrations AND a.grantee <> c.relowner
          AND a.privilege_type IN ('INSERT', 'UPDATE', 'DELETE', 'TRUNCATE')
    LOOP
        EXECUTE format('REVOKE INSERT, UPDATE, DELETE, TRUNCATE ON %s FROM %s', migrations,
                       grantee);
    END LOOP;
END $$;

-- The record of the providers' events is written once and removed, never changed: the
-- role a server runs as is given no UPDATE of it (nor TRUNCATE), whatever the owner's
-- default privileges gave, so that a server broken into cannot make an event that was
-- taken read as one that was not.
DO $$
DECLARE
    events regclass := to_regclass(format('%I.mail_events', current_schema()));
    grantee text;
BEGIN
    FOR grantee IN
        SELECT DISTINCT CASE WHEN a.grantee = 0 THEN 'PUBLIC' ELSE quote_ident(r.rolname) END
        FROM pg_class AS c
        CROSS JOIN LATERAL aclexplode(c.relacl) AS a
        LEFT JOIN pg_roles AS r ON r.oid = a.grantee
        WHERE c.oid = events AND a.grantee <> c.relowner
          AND a.privilege_type IN ('UPDATE', 'TRUNCATE')
    LOOP
        EXECUTE format('REVOKE UPDATE, TRUNCATE ON %s FROM %s', events, grantee);
    END LOOP;
END $$;
