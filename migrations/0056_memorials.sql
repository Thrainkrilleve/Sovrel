-- SPDX-FileCopyrightText: 2026 Thrainkrilleve
-- SPDX-License-Identifier: AGPL-3.0-only

-- Ascended: a memorial for a pilot who will never register or sign in again.
--
-- Rows here are public identity only (character id, name, corporation, portrait URL on
-- images.evetech.net) plus the date and note an admin typed. No mail, wallet, location,
-- tokens or other private ESI data. Nothing in the character-sweep retention deletes
-- these tables. Deleting the account does not delete the memorial.

INSERT INTO permissions (code, description) VALUES
    ('members.memorial', 'Mark a pilot as ascended, and edit or undo that record');

CREATE TABLE memorials (
    id                UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    -- The character shown on the page: the main, or the one unregistered character.
    character_id      BIGINT NOT NULL,
    character_name    TEXT NOT NULL,
    corporation_id    BIGINT NOT NULL,
    corporation_name  TEXT NOT NULL DEFAULT '',
    -- Public portrait on CCP's image server. Not an uploaded image and not private ESI.
    portrait_url      TEXT NOT NULL,
    -- Set when the pilot had an account. Null for a character who never registered.
    account_id        UUID REFERENCES accounts(id) ON DELETE SET NULL,
    passed_on         DATE NOT NULL,
    note              TEXT NOT NULL DEFAULT '',
    created_by        UUID REFERENCES accounts(id) ON DELETE SET NULL,
    updated_by        UUID REFERENCES accounts(id) ON DELETE SET NULL,
    created_at        TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at        TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT memorials_name_len CHECK (char_length(character_name) BETWEEN 1 AND 128),
    CONSTRAINT memorials_corp_name_len CHECK (char_length(corporation_name) <= 128),
    CONSTRAINT memorials_note_len CHECK (char_length(note) <= 500),
    CONSTRAINT memorials_portrait_public CHECK (portrait_url LIKE 'https://images.evetech.net/characters/%')
);

CREATE UNIQUE INDEX memorials_one_character ON memorials (character_id);
CREATE UNIQUE INDEX memorials_one_account ON memorials (account_id) WHERE account_id IS NOT NULL;

-- Every character the memorial covers (main and alts, or the single unregistered id).
-- No foreign key to characters: an unregistered id is not in that table, and deleting a
-- character must not delete the memorial. Compliance and background jobs exclude these ids.
CREATE TABLE memorial_characters (
    character_id      BIGINT PRIMARY KEY,
    memorial_id       UUID NOT NULL REFERENCES memorials(id) ON DELETE CASCADE,
    character_name    TEXT NOT NULL,
    corporation_id    BIGINT NOT NULL,
    corporation_name  TEXT NOT NULL DEFAULT '',
    CONSTRAINT memorial_characters_name_len CHECK (char_length(character_name) BETWEEN 1 AND 128),
    CONSTRAINT memorial_characters_corp_name_len CHECK (char_length(corporation_name) <= 128)
);

CREATE INDEX idx_memorial_characters_memorial ON memorial_characters (memorial_id);
CREATE INDEX idx_memorial_characters_corp ON memorial_characters (corporation_id);
