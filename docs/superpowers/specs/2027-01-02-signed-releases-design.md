# Releases built on GitHub and signed by SignPath

Status: draft, waiting for approval. Nothing here is built, and nothing has been sent to SignPath.

## Why

Microsoft's scanner takes Paddock for malware by guess (`Wacatac.B!ml`), and Windows warns about an unknown
publisher. A program that only prints "hello", built the same way, gets the same label, so the code is not the cause.
A signature shows who stands behind a file. It is no guarantee: a signed file that is new can still cause a warning.

## Goals

- Every release is built by GitHub from the public source, and anyone can check that.
- With SignPath's approval, the program, its uninstaller and the installer are signed.
- Nothing is published without the owner's click.

Not goals: changing the code to please scanners, releasing on every change, the Microsoft Store.

## Approaches

| | For | Against |
|---|---|---|
| **A. GitHub build now, SignPath when Paddock is better known** (recommended) | Useful at once; SignPath requires this build anyway | Two steps |
| B. Apply first, build later | One step less to wait for | SignPath signs only files from such a build, and the project is three days old |
| C. Buy a certificate | No public reputation needed | Costs money every year. Microsoft's own service takes individuals only in the US and Canada |

## What SignPath asks, and where Paddock stands on 2 January 2027

Source: <https://signpath.org/terms>

| Condition | Paddock |
|---|---|
| Open source license, no proprietary parts | Met: MIT. All packages allow MIT or Apache 2.0; one adds Unicode-3.0 |
| Already released in the form to be signed | Met: 1.0.0 and 1.1.0 |
| Features described, uninstaller provided | Met |
| No system change without warning | Believed met: taskbar, Start, folder and menu changes are off until chosen |
| Product name and version in every file | Met for the program. The installer pads its name with spaces; check SignPath's rule |
| Built on GitHub's own machines | **Missing**: part 1 |
| "Code signing policy" on the home and release pages | **Missing**: text below, to be added once SignPath agrees |
| Two-step sign-in for GitHub and SignPath | **Owner to confirm** |
| "A certain verifiable reputation" | **Weak**: 3 days old, no stars, about 5 installer downloads, some of them our own tests |

The last line is the real risk. SignPath decides freely and does not discuss refusals, so it is better to apply once,
with something to show: users, issues from other people, a mention elsewhere. They name no number.

## Part 1: build on GitHub (no SignPath needed)

`.github/workflows/check.yml`, for every pull request and push to `main`:
- `cargo test`, then `cargo clippy --release --all-targets -- -D warnings`, on `windows-2025`. The 18 tests that need a
  real desktop stay manual.

`.github/workflows/release.yml`, for a pushed tag `v*`:
1. Stop if the tag is not the version in `Cargo.toml`, or if the commit is not on `main`.
2. Run the same tests.
3. Run `installer\build.ps1` as it is. Inno Setup 6 and Rust are on GitHub's machine.
4. Record the origin with `actions/attest`. Anyone can then run
   `gh attestation verify Paddock-Setup-X.exe --repo pchaikalis/Paddock`.
5. Save a **draft** release with the installer, its checksum, and `docs/releases/X.md` with the checksum filled in.

The owner reads the draft and publishes it by hand.

Rules:
- `rust-toolchain.toml` fixes the Rust version, so that this PC and GitHub build with the same one.
- No build cache in the release workflow. Actions are fixed to a commit, not a tag that can move.
- Each job gets only the rights it needs: `contents: write` only to save the draft, `id-token` and `attestations` only
  to record the origin.

## Part 2: apply

After part 1 has made one release. The owner sends the application and accepts SignPath's terms. Draft answers; the form
did not load without its cookies, so its exact questions are still unknown:

- **Project:** Paddock, <https://github.com/pchaikalis/Paddock>, MIT
- **Description:** A lightweight desktop organizer for Windows 11. It groups desktop items into fences and can restyle
  the taskbar, the Start menu and folder windows. Written in Rust, no administrator rights, no network connections.
- **Download page:** <https://github.com/pchaikalis/Paddock/releases>
- **Files to sign:** `paddock.exe`, its uninstaller, `Paddock-Setup-X.exe`
- **Build:** GitHub Actions on GitHub's machines, `.github/workflows/release.yml`
- **Team:** one maintainer, who is author, reviewer and approver
- **Why signing matters:** Microsoft Defender flags unsigned builds as `Wacatac.B!ml` by machine learning
- **Reputation:** real numbers on the day of applying, nothing rounded up

Text for the README and release pages, **only after approval**, because until then it would not be true:

> **Code signing policy.** Free code signing provided by [SignPath.io](https://signpath.io), certificate by
> [SignPath Foundation](https://signpath.org). Committer, reviewer and approver:
> [pchaikalis](https://github.com/pchaikalis). This program will not transfer any information to other networked systems
> unless specifically requested by the user or the person installing or operating it.

## Part 3: sign (after approval)

The release workflow gets two signing steps, because the installer contains the program:
1. Build `paddock.exe`, and let Inno Setup write its uninstaller (`SignedUninstaller=yes`). SignPath signs both.
2. Build the installer from the signed files. SignPath signs it.
3. Check all three signatures, then record the origin and save the draft as in part 1.

Each signing request waits for the owner's approval at SignPath: two per release. Windows will show **SignPath
Foundation** as the publisher, not pchaikalis. The access token is a GitHub secret that the owner adds; it is never in
the source or a chat.

To ask SignPath: may the uninstaller, which Inno Setup makes, be signed as part of the project?

## If something fails

- A failing check or signature stops the workflow before the draft is saved. Nothing unsigned is released by accident.
- If SignPath refuses, part 1 stays useful, and building on this PC keeps working.

## How it is tested

- Part 1: a test tag such as `v1.1.1-test` on a branch must be refused; then a real run that ends in a draft, whose installer
  is checked with `gh attestation verify` and installed in Windows Sandbox.
- Part 3: `Get-AuthenticodeSignature` is valid for all three files, and an update from an unsigned version keeps fences
  and settings.
