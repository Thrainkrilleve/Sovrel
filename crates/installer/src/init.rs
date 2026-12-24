// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! `init`: a new install in an empty folder. The questions, checks, secrets and `.env` come
//! from `sovrel-setup`, which bare-metal setup shares; this module asks in the terminal (or reads
//! environment variables without one) and writes the Docker files.
//!
//! It writes docker-compose.yml, .env and backups/: random database passwords, the vault key,
//! the backup key pair and the one-time setup link. The secrets are shown once; the backup
//! secret key is never written to a file.

use std::io::Write;
use std::path::Path;

use dialoguer::theme::ColorfulTheme;
use dialoguer::{Input, Password};
use sovrel_setup::{Answers, Ask, BackupKey, Generated, Https, Install, Question};

use crate::docker::{self, Ctx, Res};

/// What a new install hands back, to be shown once and then forgotten.
pub struct Written {
    pub install: Install,
    pub generated: Generated,
    pub backup: BackupKey,
}

impl Written {
    pub fn setup_link(&self) -> String {
        sovrel_setup::setup_link(&self.install.public_url, &self.generated.setup_token)
    }
}

/// Refuses a folder a new install can't go in, with what to do instead.
pub fn check_folder(ctx: &Ctx) -> Res<()> {
    if !ctx.mounted() {
        return Err("mount a folder at /work: docker run --rm -it -v \"${PWD}:/work\" ...".into());
    }
    if !is_mount(&ctx.work) {
        return Err(
            "nothing is mounted at /work, so the files would vanish with the container. Add -v \"${PWD}:/work\"."
                .into(),
        );
    }
    let probe = ctx.work.join(".sovrel-install-probe");
    std::fs::write(&probe, "").map_err(|_| "can't write to the mounted folder".to_string())?;
    let _ = std::fs::remove_file(&probe);
    if ctx.is_git() {
        return Err("this folder is a git checkout, and overwriting its docker-compose.yml would make the next git pull fail. Either keep updating it with git (git pull, then docker compose up -d --build), or move to the installer: copy .env into a new, empty folder, add BACKUP_DIR=<this folder>/backups to it so the old backups stay in use, and run upgrade there. Don't mix the two in one folder.".into());
    }
    let version = ctx
        .own_version()
        .ok_or("this installer image has no compose file")?;
    for f in [".env", "docker-compose.yml"] {
        if ctx.work.join(f).exists() {
            return Err(format!(
                "{f} already exists here. To move an install to {version}, run upgrade instead of init."
            ));
        }
    }
    Ok(())
}

/// Whether `dir` is a mount point (Linux), so files written there outlive the container. Where
/// mounts can't be read (tests on another system), any existing folder counts.
fn is_mount(dir: &Path) -> bool {
    match std::fs::read_to_string("/proc/mounts") {
        Ok(m) => {
            let want = dir.to_string_lossy();
            m.lines()
                .any(|l| l.split_whitespace().nth(1) == Some(want.as_ref()))
        }
        Err(_) => dir.is_dir(),
    }
}

/// Generates the secrets and writes the install's files.
pub fn write(ctx: &Ctx, install: &Install) -> Res<Written> {
    let example = ctx.read(&ctx.example())?;
    let compose = ctx.read(&ctx.new_compose())?;
    let backup = sovrel_setup::backup_key("age-keygen")?;
    let generated = Generated::new();
    let env = sovrel_setup::env_file(&example, install, &generated, &backup.recipient);
    docker::write_file(ctx, &ctx.env_file(), &env, true)?;
    docker::write_file(ctx, &ctx.compose_file(), &compose, false)?;
    let backups = ctx.work.join("backups");
    std::fs::create_dir_all(&backups).map_err(|e| format!("can't make backups/: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&backups, std::fs::Permissions::from_mode(0o700));
    }
    docker::give_to_owner(ctx, &backups);
    Ok(Written {
        install: install.clone(),
        generated,
        backup,
    })
}

/// Asks on the terminal; the default is shown and taken on Enter.
struct Terminal(ColorfulTheme);

impl Ask for Terminal {
    fn ask(&mut self, q: &Question) -> Result<String, String> {
        if let Some(note) = &q.note {
            println!("\n{note}\n");
        }
        if q.secret {
            let mut p = Password::with_theme(&self.0).with_prompt(q.prompt);
            if q.optional {
                p = p.allow_empty_password(true);
            }
            return p.interact().map_err(|e| e.to_string());
        }
        let mut i = Input::<String>::with_theme(&self.0)
            .with_prompt(q.prompt)
            .allow_empty(q.optional);
        if let Some(d) = &q.default {
            i = i.default(d.clone());
        }
        i.interact_text().map_err(|e| e.to_string())
    }
}

/// No terminal: a default is taken, an optional question is left empty, anything else stops
/// the run and names the variable to set.
struct NoTerminal;

impl Ask for NoTerminal {
    fn ask(&mut self, q: &Question) -> Result<String, String> {
        match (&q.default, q.optional) {
            (Some(d), _) => Ok(d.clone()),
            (None, true) => Ok(String::new()),
            (None, false) => Err(format!(
                "{}: set {} (docker run -e {}=...), or run with -it to answer here.",
                q.prompt, q.key, q.key
            )),
        }
    }
}

/// `init` on the command line and from the menu. Answers come from `given` first (the menu's
/// test-install name and port), then the environment, then the terminal.
pub fn run(ctx: &Ctx, tty: bool, given: &[(&str, String)]) -> Res<()> {
    check_folder(ctx)?;
    let version = ctx.own_version().unwrap_or_default();
    println!("Sovrel {version} installer. Answers go into .env, which you can edit later.");
    println!(
        "The EVE application comes from https://developers.eveonline.com (docs: Installation, step 1)."
    );
    println!();
    let lookup = |k: &str| {
        given
            .iter()
            .find(|(g, _)| *g == k)
            .map(|(_, v)| v.clone())
            .or_else(|| std::env::var(k).ok())
    };
    let mut terminal = Terminal(ColorfulTheme::default());
    let ask: &mut dyn sovrel_setup::Ask = if tty { &mut terminal } else { &mut NoTerminal };
    let mut answers: Answers = sovrel_setup::collect(lookup, ask)?;
    sovrel_setup::collect_site(&mut answers, lookup, ask)?;
    let install = answers.check()?;
    let w = write(ctx, &install)?;

    println!();
    println!("Wrote docker-compose.yml, .env and backups/.");
    print!(
        "{}",
        sovrel_setup::save_screen(Some(&w.backup), Some(&w.generated.vault_key))
    );
    if tty {
        loop {
            print!("Type saved when both are stored: ");
            let _ = std::io::stdout().flush();
            let mut line = String::new();
            if std::io::stdin()
                .read_line(&mut line)
                .map_err(|e| e.to_string())?
                == 0
            {
                return Err("no answer".into());
            }
            if line.trim() == "saved" {
                break;
            }
        }
        // Scroll the secrets off a shared screen.
        print!("\x1b[2J\x1b[H");
    }
    let port = install.test.as_ref().map_or(8080, |t| t.port);
    println!("Next:");
    println!();
    println!("  1. Start Sovrel:   docker compose up -d");
    match install.https {
        Https::Tunnel => println!(
            "  2. In Cloudflare, point the tunnel's public hostname at http://sovrel:8080 (docs: Installation, HTTPS)."
        ),
        Https::Caddy => println!(
            "  2. Point DNS for {} at this server and open ports 80 and 443. Caddy gets the certificate.",
            install.host
        ),
        Https::Proxy => println!(
            "  2. Point your proxy at http://127.0.0.1:{port} (docs: Installation, HTTPS)."
        ),
        Https::None => println!("  2. Nothing to set up: Sovrel answers on this PC only."),
    }
    println!(
        "  3. Open this setup link and sign in with your main character. It makes you superadmin,"
    );
    println!("     once. It is also in the log (docker compose logs sovrel) until it is used:");
    println!();
    println!("     {}", w.setup_link());
    println!();
    Ok(())
}
