How a new version gets out. For what users see of it, go to
[Installing and updating](Installing-and-updating).

`.github/workflows/release.yml` builds the files on GitHub and
publishes them:

```
checks ─┬─► arch     (archlinux container, makepkg)          ─┐
        ├─► deb-rpm  (ubuntu:24.04, nfpm) ─► test-pkgs       ├─► publish ─► repos (tags only)
        └─► windows  (debian:13 container, cargo-xwin)       ─┘
```

A tag push publishes the release; **Run workflow** stops after the builds and
leaves the files as the run's artifacts. Nothing is cached
between runs: a tag can only read caches saved on `main`, so releases tagged
on other branches would never find one. Most of the Windows job's time is
cargo-xwin downloading Microsoft's files (about 10 minutes).

**To release:**

1. Set `version` in `src-tauri/Cargo.toml`, and `prerelease` under
   `[package.metadata]` (`true` → pre-release, `false` → latest).
2. In `CHANGELOG.md`, rename `[Unreleased]` to `[<version>] - <date>` and add
   a new empty `[Unreleased]` above it.
3. Commit, then `git tag v<version>` and `git push origin v<version>`.

Never move a published tag to another commit; release a new version instead.

The `checks` job fails in seconds if the tag isn't `v` + the Cargo.toml
version, `prerelease` isn't a boolean, or CHANGELOG.md has no notes for that
version.

## Package repositories

The Linux packages can't update themselves, so each release also goes into
signed pacman, apt and dnf repositories on GitHub Pages:

```
                                      ┌─► pacman ─► pacman -Syu
GitHub releases ─► build-repo.sh ─────┼─► apt    ─► apt upgrade
                   (signs everything) └─► dnf    ─► dnf upgrade
```

`.github/workflows/pages.yml` runs `packaging/repos/build-repo.sh`, after
`publish` on a tag push or with its own **Run workflow** button (only shown
once the file is on the default branch). It rebuilds the whole site from the
releases each time, because a Pages deploy replaces the whole site. Each
repository has only the newest package:

| | Normal releases | Pre-releases too |
|---|---|---|
| pacman | `ytmdesktop/x86_64/` | `ytmdesktop-beta/x86_64/` |
| apt | `deb/`, suite `stable` | `deb/`, suite `beta` |
| dnf | `rpm/stable/` | `rpm/beta/` |

The beta ones hold the newest release of either kind, so beta users also get
the final version. The normal apt and dnf ones are empty until 2.0.0, the
first normal release with a `.deb` and `.rpm`: an empty repository works and
fills later, a missing one is an error on every update.

**What is signed**, all with one key:

| | Signed | Which vouches for |
|---|---|---|
| pacman | package and database | |
| apt | `InRelease` | the package list, which has the `.deb`'s checksum |
| dnf | package and `repomd.xml` | the package list |

Arch packages with a `_` in their version (2.0.0 beta 1 and 2) are left out:
they would never update to 2.0.0.

**One-time setup:**

1. Make a signing key without a passphrase (CI can't type one), and back it up
   somewhere safe. If it's lost, every user has to run `add-repo.sh` again.
2. Save the private key as the repository secret `PACMAN_SIGNING_KEY` (named
   when there was only pacman; it signs all three).
3. Settings → Pages → Source: **GitHub Actions**.
4. Settings → Environments → `github-pages` → Deployment branches and tags:
   add the tag rule `v*`. By default only the default branch may deploy.
