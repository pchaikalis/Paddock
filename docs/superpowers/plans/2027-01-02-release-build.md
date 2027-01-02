# Releases built on GitHub: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A pushed version tag makes GitHub test and build Paddock and save a draft release whose origin anyone can check.

**Architecture:** Two thin workflows. What can go wrong is in `installer\release-notes.ps1`, which has its own test and runs here too.

**Tech Stack:** GitHub Actions, PowerShell 5.1, Rust, Inno Setup 6

**Spec:** `docs/superpowers/specs/2027-01-02-signed-releases-design.md`, part 1 only

## Global Constraints

- Nothing is published: the workflow ends with a draft.
- Actions are fixed to a commit. No build cache. Each job has only the rights it needs.
- The tag reaches scripts through the environment, never as text pasted into a command.
- No SignPath step and no claim of signing anywhere.

## Review Focus

- A tag that is not the version, or not on `main`: refused before anything is built.
- Notes without the place for the checksum, or for another version: refused.
- Notes with CRLF or LF: same result.
- A draft that exists already: the run fails and changes nothing.
- A pull request from a fork: gets no rights to write.

### Task 1: One Rust version

**Files:** Create `rust-toolchain.toml`

- [ ] Channel `1.101.0`, profile `minimal`, component `clippy`
- [ ] `rustc --version` prints 1.101.0; `cargo test` passes

### Task 2: Checks and notes

**Files:** Create `installer\release-notes.ps1`, `installer\release-notes.test.ps1`

**Interfaces:** `release-notes.ps1 -Tag v1.1.0 [-Root folder] [-Main origin/main] [-Checksum file -Out file]`. Without `-Out` it only checks. It throws with one clear sentence.

- [ ] Test first, in a temporary repository: right tag passes; wrong version, missing notes, missing place for the checksum and a commit outside `main` are refused; the notes get the checksum, lose their title, and keep lists, paragraphs and code
- [ ] See it fail, write the script, see it pass

### Task 3: Workflows

**Files:** Create `.github/workflows/check.yml`, `.github/workflows/release.yml`

- [ ] `check.yml`: pull request, push to `main`, and called by the release: script test, `cargo test --locked`, clippy
- [ ] `release.yml`: tag `v*`: `verify` (tag and notes), `check`, `build` (installer, origin), `draft`
- [ ] Both files parse; every script step runs here with the same commands

### Task 4: Documentation

**Files:** Modify `README.md` (Build), `docs/release-check.md` (how to release)

- [ ] How to release, and how to check a download; 1.1.0 and older were built on a PC and have no proof of origin
