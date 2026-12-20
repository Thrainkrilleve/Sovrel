// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! `backup export <name> [<folder>]`: copies one backup out of the backup folder, still
//! encrypted, for keeping somewhere else (a USB disk, a NAS, another machine).
//!
//! The copy is made by the backup container, with the target folder mounted from the host, so
//! any folder on the host works: a relative one is inside the install folder, an absolute one
//! (`/mnt/usb`, `D:\Sovrel`) anywhere Docker can mount. The file is copied as it is; nothing
//! is decrypted, so the secret key is never needed here. An existing file is never
//! overwritten, and the copy is compared with the original before it counts.

use crate::docker::{self, Ctx, Res};
use crate::envfile;
use crate::report::Report;
use crate::restore;

/// Where an export goes when no folder is given: `exports/` in the install folder.
pub const DEFAULT_FOLDER: &str = "./exports";

/// A folder argument the export accepts: a relative path without `..`, or an absolute host
/// path. No characters a shell or Docker's `-v` would read differently.
pub fn valid_folder(folder: &str) -> bool {
    let f = folder.trim();
    // A colon only as a Windows drive letter's (`D:\…`); anywhere else Docker's -v would
    // read it as the start of the next field.
    let colons_ok = match f.matches(':').count() {
        0 => true,
        1 => envfile::is_absolute_host_path(f) && !f.starts_with('/'),
        _ => false,
    };
    !f.is_empty()
        && f.len() <= 400
        && colons_ok
        && f.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '/' | '\\' | '.' | '_' | '-' | ' ' | ':')
        })
        && !f.split(['/', '\\']).any(|part| part == "..")
}

/// Copies `name` into `folder` and returns where it went, as a path on the host.
pub fn run(ctx: &Ctx, name: &str, folder: Option<&str>, r: &dyn Report) -> Res<String> {
    if !restore::valid_name(name) {
        return Err(format!(
            "\"{name}\" isn't a backup name. Run restore with no name for the list."
        ));
    }
    let backup = restore::list(ctx)?
        .into_iter()
        .find(|b| b.name == name)
        .ok_or_else(|| format!("there's no backup named {name} in the backup folder"))?;
    let folder = folder
        .map(str::trim)
        .filter(|f| !f.is_empty())
        .unwrap_or(DEFAULT_FOLDER);
    if !valid_folder(folder) {
        return Err(format!(
            "\"{folder}\" isn't a folder the export can use. Give a folder inside the install folder (exports) or a full path such as /mnt/usb or D:\\Sovrel, without .. or special characters."
        ));
    }
    let host = if envfile::is_absolute_host_path(folder) {
        folder.to_string()
    } else {
        // Made here, so it belongs to the install folder's owner and not to root.
        let local = ctx.work.join(folder.trim_start_matches("./"));
        std::fs::create_dir_all(&local)
            .map_err(|e| format!("can't make {}: {e}", local.display()))?;
        docker::give_to_owner(ctx, &local);
        envfile::host_join(&ctx.host_dir()?, folder)
    };
    if !backup.encrypted {
        r.warn(&format!(
            "{name} isn't encrypted. Anyone who gets the copy can read the whole database."
        ));
    }
    r.step(&format!("Copying {name} to {host}"));
    // $1 is the checked file name. cp -n never overwrites; cmp checks the copy byte for byte.
    // The backup container runs as root, so the copy gets the target folder's owner (and
    // stays readable by that owner only, like the backups themselves). chmod comes first:
    // once the file is someone else's, root without FOWNER can't change its mode.
    let script = "set -e; umask 077; \
        if [ -e \"/export/$1\" ]; then echo \"$1 is already in that folder; nothing was copied\" >&2; exit 3; fi; \
        cp -n \"/backups/$1\" \"/export/$1\"; \
        cmp \"/backups/$1\" \"/export/$1\"; \
        chmod 600 \"/export/$1\"; \
        chown \"$(stat -c %u:%g /export)\" \"/export/$1\" 2>/dev/null || true; \
        stat -c %s \"/export/$1\"";
    let out = docker::capture(ctx.compose()?.args([
        "run",
        "--rm",
        "--no-deps",
        "-T",
        // The service drops every capability but DAC_OVERRIDE; giving the copy to the
        // folder's owner needs CHOWN, for this one run only.
        "--cap-add",
        "CHOWN",
        "-v",
        &format!("{host}:/export"),
        "--entrypoint",
        "sh",
        "backup",
        "-c",
        script,
        "export",
        name,
    ]))?;
    let bytes: u64 = out.trim().parse().unwrap_or(0);
    if bytes != backup.bytes {
        return Err(format!(
            "the copy is {bytes} bytes but the backup is {}; check the target disk",
            backup.bytes
        ));
    }
    let sep = if host.contains('\\') && !host.contains('/') {
        '\\'
    } else {
        '/'
    };
    let path = format!("{}{sep}{name}", host.trim_end_matches(['/', '\\']));
    r.ok(&format!(
        "Copied {name} ({}) to {path}. It is still encrypted: restoring it needs the backup secret key.",
        restore::size(bytes)
    ));
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders() {
        for ok in [
            "exports",
            "./exports",
            "/mnt/usb",
            "/mnt/usb drive",
            r"D:\Sovrel",
            "D:/x",
        ] {
            assert!(valid_folder(ok), "{ok}");
        }
        for bad in [
            "",
            "../elsewhere",
            "/mnt/../etc",
            "/mnt/usb:/etc",
            "a:b",
            "$(id)",
            "/mnt/usb;rm",
            "x\ny",
        ] {
            assert!(!valid_folder(bad), "{bad}");
        }
    }
}
