// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Encrypted database backups for Sovrel: the backup image's program, and `sovrel backup` on a
//! bare-metal install later (bare-metal slice 6). It replaces `docker/backup/backup.sh` and
//! `restore.sh` with the same files, names, settings, status row and messages.
//!
//! The PostgreSQL client tools (`pg_dump`, `pg_restore`, `psql`, `pg_isready`, the same major
//! as the server) and the `age` program do the work they did before; the S3-compatible copy goes
//! through `rusty-s3` and `reqwest`, so the AWS CLI is no longer needed.

pub mod notify;
pub mod plan;
pub mod restore;
pub mod run;
pub mod s3;
pub mod settings;
pub mod status;
