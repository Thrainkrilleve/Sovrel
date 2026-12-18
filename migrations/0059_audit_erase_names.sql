-- SPDX-FileCopyrightText: 2026 Thrainkrilleve
-- SPDX-License-Identifier: AGPL-3.0-only

-- The audit log stays append-only. Two changes to a row are allowed, and nothing else:
-- - its actor's account is deleted: `actor_account_id` becomes NULL (as since 0004);
-- - that account is erased: the pilot names `character_name`, `name`, `main_name` and `pilot`
--   are taken out of `metadata`.
-- Erase (and deleting an account from Admin → Users) strips those names. Before this, the
-- trigger refused it, so Erase failed for any account with an audit entry.
CREATE OR REPLACE FUNCTION audit_logs_block_mutation() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'UPDATE'
       AND (NEW.id, NEW.action, NEW.target_type, NEW.target_id, NEW.client_ip, NEW.created_at)
           IS NOT DISTINCT FROM
           (OLD.id, OLD.action, OLD.target_type, OLD.target_id, OLD.client_ip, OLD.created_at)
       AND (NEW.actor_account_id IS NOT DISTINCT FROM OLD.actor_account_id
            OR (NEW.actor_account_id IS NULL AND OLD.actor_account_id IS NOT NULL))
       AND (NEW.metadata IS NOT DISTINCT FROM OLD.metadata
            OR NEW.metadata IS NOT DISTINCT FROM
               (OLD.metadata - ARRAY['character_name', 'name', 'main_name', 'pilot']))
    THEN
        RETURN NEW;
    END IF;
    RAISE EXCEPTION 'audit_logs is append-only (% rejected)', TG_OP;
END;
$$;
