# Starter

A small, working [Sovrel](https://github.com/Thrainkrilleve/Sovrel) add-on to copy: one page,
three API routes, a background job, a permission and storage. You need Rust and nothing from
Sovrel's own code.

## Make it yours

1. Copy this folder and name it after your add-on, such as `ore-prices`.
2. Put that name in `addon.toml` (`slug`, and `name` as pilots see it) and in `Cargo.toml`
   (`name`). The slug is lowercase letters, digits and `-`.
3. Build it:

   ```
   ./build.sh       # Linux and macOS
   ./build.ps1      # Windows
   ```

   The first run installs Rust's WebAssembly target and the `sovrel-addon` kit, and makes a
   signing key next to the folder. **Keep that key**: updates must be signed with it.
4. Upload the `.sovrel-addon` file on **Admin → Add-ons** in Sovrel.

With the kit already installed, `sovrel-addon new ore-prices` makes this same folder with your
name filled in (`--ts` for TypeScript).

## What's here

| File | What it is |
|---|---|
| `addon.toml` | What the add-on is and what it asks for. The admin approves it on install. |
| `src/lib.rs` | The add-on: answers requests to `/api/v1/addons/<slug>/` and runs its job. |
| `ui/` | Its page, shown in a sandboxed frame inside Sovrel. |
| `wit/sovrel-addon.wit` | The interface to Sovrel, with every call explained. `sovrel-addon wit` refreshes it. |
| `build.sh`, `build.ps1` | Build, sign and pack. |

## While you work

`sovrel-addon dev --server http://localhost:8080 --key ../<slug>.key` rebuilds and reinstalls
the add-on on a local Sovrel each time you save, and prints its log. Set `SOVREL_SESSION` to
your admin session cookie (`sovrel_session`) first.

[Writing add-ons](../../../docs/wiki/Writing-Add-ons.md) covers every host call, the limits, and
how to publish. For bigger examples, see
[Fleet Activity](../../../addons/fleet-activity) and
[Structure Fuel](../../../addons/structure-fuel).

This folder is yours: license it as you like.
