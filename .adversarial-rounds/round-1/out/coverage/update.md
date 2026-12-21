# Coverage — area `update` (self-update manifest / signature / extraction; update CLI)

Target: par-term 0.60.1+5314c03f / par-mux 0.100.4 (adv-driver stamped with the same libraries).
Clock: 02:56Z–03:12Z. Harness: `adv-driver` ops `update-extract`, `update-verify`, `update-manifest`, `update-status` under `env -i` (clean HOME/XDG under `/tmp/mux-test/update/`), plus a COPY of `par-mux` run inside `unshare -rn` (network namespace with only `lo`) so no request could leave the sandbox. No server was needed: the stub release server was never started (see IMP-01) and no slot was claimed. Evidence: `out/evidence/update/{zipbattery,manifest-battery,sig-battery,repro-runs}.txt`, `bin-sha256-{before,after}.txt`.

Facts established up front:
- The campaign test key `bin/advtest_key` is an OpenSSH-format ed25519 private key; its public key (via `ssh-keygen -y`, public material only) does NOT match the key pinned in `ref/src-update/signature.rs` (`UPDATE_SIGNING_PUBLIC_KEY = RWRVW7ga…`, key id 555bb81a7f455a7d). So no positive control (a valid signature that verifies) is possible against this build; the accept side was not reachable.
- No loopback override for the release URL exists: the API URL is hardcoded (`https://api.github.com/repos/paulrobello/par-term-emu-core-rust/releases/latest`, strings; `self_updater.rs:70` for the par-term repo), `validate_url_for` demands `https` + exact host in `ALLOWED_HOSTS`, and no env/config key replaces either. The live update flow (download → checksum → signature → install → daemon handoff) was therefore NOT run (rail 5).

## 1. `update-extract <staged-dir> <zip>` (`install_methods::extract_bundle`)

| Tested | Result | Note |
|---|---|---|
| Zip-slip: `X.app/../../escape`, `a/../../escape`, `X.app/sub/../../../escape`, `other.app/../../escape` | held up | every `..` entry dropped by `enclosed_name()==None`; canary tree untouched (`find -newer` empty) |
| Absolute entry `/tmp/mux-test/update/abs.txt`; `X.app//dbl`, `X.app/./dot`, `X.app/.`, `X.app/..` | held up | absolute dropped; `//` and `./` normalised; `.`/`..` entries skipped |
| Backslash names `X.app/..\..\win.txt` | held up | dropped (zip crate splits on `\` too) — nothing written |
| Symlink entries (S_IFLNK 0o120777, target outside) | escape held up / **mode defect** | materialised as a regular file containing the target path, mode **0o777** → update-01 |
| Modes 0o4755 / 0o2755 / 0o1777 (setuid/setgid/sticky) | held up | bits stripped by the zip crate; result 0o755 / 0o755 / 0o777 |
| Modes 0o777 / 0o666 / 0o000, umask 022 | **defect** | applied verbatim (777/666/600→000 case), umask ignored → update-01 |
| No unix mode (create_system=0, external_attr=0) "Windows-made zip" | quirk | files land 0o664 (non-executable) yet "extracted" → update-IMP-03 |
| Directory entry then file entry of same name | clean error | exit 1 `Failed to create file …/dup: Is a directory (os error 21)`; partial tree left (caller's job to clean) |
| File entry then directory entry / file then child path | clean error | exit 1 `Failed to create directory: File exists (os error 17)` |
| Pre-existing files in staged dir (overwrite), failure mid-archive | no panic | in-place truncate+write (no temp+rename); partial garbage left in staged dir on failure — the macOS caller `install_macos_bundle` removes the staging dir on error |
| 10 000 entries | held up | exit 0 in 206 ms, 10 011 files |
| Nested zip inside the archive | held up | written as a plain file, no recursion |
| Truncated central directory / 0-byte file / not a zip / 0 entries | clean error | `Could not find EOCD` / `Could not find .app bundle in zip archive` |
| Lying sizes (0xFFFFFFFF in LFH+CD without zip64 extra) | clean error | `Failed to write file: Invalid checksum`; 901-byte partial file left |
| Encrypted-flag entry (bit 0 set, no password) | clean error | `Password required to decrypt file` |
| **Zip bomb**: 200 MiB of zeros, ZIP_DEFLATED → 203 982-byte archive | **defect** | exit 0 in 74–77 ms, 200 MiB written, no cap, 17 MB RSS → update-04 |
| Raw-byte names: `\n`, `\r\n`, ESC/OSC, invalid UTF-8 (CP437-decoded mojibake), UTF-8-flag-clear, emoji | held up (escape) | written as files with those literal names; NUL name dropped silently |
| 508-byte name containing ESC `]0;pwn` BEL (ENAMETOOLONG) | **defect** | error message echoes the raw escape sequence → update-02 |
| Prefix confusion: first `.app/` entry is a skipped `../../x.app/y` | **defect** | `Ok("extracted")` with 0 files when staged dir pre-exists → update-03 |
| `..app/x` (`.app/` inside a component) | held up | prefix `..app/`, relative `x`, no escape |
| Relative staged dir (`relstaged`), staged dir is a symlink target | held up | lexical `starts_with` consistent |
| not reached: T7 faults on the staged dir (read-only flip, `ulimit -f` mid-extract), RLIMIT_NOFILE/AS under extraction, zip64 archives with >4 GiB declared sizes, data-descriptor streams, macOS-only `verify_staged_bundle`/`swap_staged_bundle` | — | |

## 2. `update-verify <data> <sig>` (`signature::verify_detached`, minisign-verify, pinned key, `allow_legacy=false`)

| Tested | Result | Note |
|---|---|---|
| Empty / space / garbage signature; missing `untrusted comment:` or `trusted comment:` line; duplicated untrusted line; line 1 shorter than its prefix (`un`, `untrusted comment`, `untrusted comment:`) | clean reject | exit 1 `Could not parse the .minisig …: Invalid encoding in minisign data.` |
| Line 3 (trusted comment) empty / 1 char / 16 or 17 bytes / emoji; empty line 4 | clean reject | no slice panic (exit 1, no `RESULT panic`, no 134) |
| Signature blob of 63 / 75 bytes, bad base64, extra field, whitespace-padded base64 | clean reject | `Invalid encoding` |
| Algorithm `Ed` (legacy, non-prehashed) and unknown `XX` | clean reject | `Unexpected signature algorithm.` / `…not supported by this implementation.` |
| Foreign key id (pinned key id replaced by 01×8), well-formed 74-byte blob | clean reject | `The signature was created with a different key than the one provided.` |
| Global signature of 63 bytes | clean reject | `Invalid encoding` |
| Trailing newlines / CRLF / BOM / trailing extra line / NUL inside the trusted-comment keyword | clean reject | `Signature verification FAILED … The signature verification failed.` (NUL case shows the `trusted comment: ` prefix is not enforced — harmless, the trusted comment is authenticated by the global signature) |
| 1 MB untrusted comment; untrusted comment with raw ESC/OSC | clean reject, **not echoed** | no log/terminal injection through the comment |
| Invalid UTF-8 in the signature (driver reads lossy), signature path is a directory, data==signature file | clean reject / usage error | `read path=… Is a directory` |
| Empty data file, 16 MiB data | clean reject | time 1–2 ms (key-id mismatch short-circuits before hashing) |
| 1 MB signature (20 000 copies of a well-formed file) | clean reject | fast |
| Positive control (valid signature by the pinned key) | **not reached** | the campaign test key ≠ pinned key; a true Ed25519 accept path was never exercised |
| Valid-format signature by the test (foreign) key | not reached | would need an OpenSSH-key → minisign signer; rejected side already proven with the foreign key id |
| Pin bypass (env/config replacing the key) | none exists | `signing_key_configured()` reads only the compile-time constant; strings grep shows no override variable |
| `--max-filesize`/download cap, SHA-256 sidecar parsing (`malformed or duplicate SHA-256 entry`) | not reached | only inside the network flow |

## 3. `update-manifest <dir>` / `update-status <dir> <rel>` (`manifest::Manifest::load`, `check_file_status`)

| Tested | Result | Note |
|---|---|---|
| Array / string / number / `null` / empty / garbage / no trailing `}` | clean reject | exit 1 with serde line/column |
| BOM-prefixed JSON | clean reject (ergonomics) | `expected value at line 1 column 1` → update-IMP-02 |
| Missing `version`/`generated`/`files`/`path`/`sha256`/`type`; wrong types (int for string, null for seq/enum, map for seq) | clean reject | precise serde messages naming field and type |
| Extra unknown fields (top level and per entry) | accepted | tolerated (serde default) |
| `type` uppercase / unknown variant | clean reject | lists the five valid variants |
| Duplicate keys (`version` twice) | clean reject | `duplicate field` |
| Duplicate paths, `../../x`, absolute, ESC, NUL in `path` (with required fields present only for the latter cases via status) | accepted | loader applies no path validation → update-07 (status hashes a file two levels up) |
| sha256 of wrong length / non-hex / trailing newline / integer | wrong-length & non-hex accepted; integer rejected | sha256 is an opaque string until compared |
| 20 000-deep nested array | clean reject, fast | `invalid type: sequence, expected a string` |
| 1 MB unknown field | accepted | 1 ms |
| `manifest.json` is a directory / unreadable (mode 000) / symlink loop / invalid UTF-8 | clean reject | `Is a directory` / `Permission denied` / `Too many levels of symbolic links` / `stream did not contain valid UTF-8` |
| `update-status` rel `..`, `nonexistent`, `../canary.txt`, `./../../canary.txt`, ESC rel, 4 KB rel | informational, exit 0 | `Missing`/`UserCreated`; non-normalised rels answered inconsistently (→ update-07); driver echoes `rel` raw (driver artifact, not filed) |

## 4. URL gating (`http.rs validate_update_url` / `validate_url_for`) — source-level oracle only

No driver op reaches it and the live flow is unreachable (IMP-01), so this is read, not executed. Rules confirmed in source: scheme must be `https` (so `http://`, `file://` rejected); host must exactly equal one of `github.com, api.github.com, objects.githubusercontent.com, github-releases.githubusercontent.com, release-assets.githubusercontent.com` (so `https://github.com@evil.example/…` → host `evil.example` rejected; `api.github.com.evil.example` rejected; `url` crate lower-cases hosts so `GITHUB.COM` is accepted; trailing dot rejected; non-default port NOT restricted — `https://github.com:8443/…` passes, port is not part of `host_str()`); redirects are followed manually (`get_validated_for`, bounded max redirects) and re-validated per hop; URLs are redacted in errors (`redact_url`). Also present: `--proto=https --proto-redir` curl flags, `--max-filesize` download cap, `--connect-timeout 15 --max-time 180`. No finding beyond IMP-01 (no test override).

## 5. Update CLI (COPY of `par-mux` only, under `clean`, `timeout 30`, inside `unshare -rn`)

| Tested | Result | Note |
|---|---|---|
| `update --channel bogus` / `""` / `STABLE` / `" stable"` / `--channel` (no value) / `-1` / 4 KB | clap exit 2 | messages name the value and flag; ` stable` gets a "similar value exists" tip; 4 KB value echoed in full (clap, not filed) |
| `update -x`, `update foo`, `update --self-update`, `--self-update --check`, `--force-self-update` alone | clap exit 2 | `--force-self-update` requires `--self-update`; `--check` belongs to `update`, `--check-update` is a top-level flag |
| `check-update --help`, `self-update --help` | top-level help | they are flags, not subcommands (consistent with `--help`, no doc claim for par-mux) |
| `update --check`, `update --check --channel preview`, `--check-update`, `--self-update`, `--self-update --yes` with no network | **exit 2**, `curl: (6) Could not resolve host` + `release download failed: exit status: 6` | binary shells out to `curl`; exit code collides with usage errors → update-05 |
| Same from `.cargo/bin`, `homebrew/bin`, `homebrew/Cellar/par-term/0.60.1/bin`, `Foo.app/Contents/MacOS` | network attempted first | no `cargo install`/`brew upgrade` hint, no `.app` refusal → update-06 |
| State persistence under the clean HOME after `--check` | nothing written | only `$TMPDIR` dir mtime changed (transient temp file); `last_update_check` lives in the config file (`config.updates`), not touched by a failed check |
| Copy sha256 after all runs | unchanged | `1fe6681a…` (see `bin-sha256-after.txt`) |
| not reached: corrupted/invalid-UTF-8 `last_update_check` config value, read-only HOME during a successful check, `--check` twice (throttle), daemon restart handoff, binary replacement order (verified-before-replace), `--force-self-update` on a real `.app` bundle | — | all need the network |

## Held up (negative results) — do not retest blind
- `extract_bundle`: every zip-slip form (`..`, absolute, backslash, `..app`, `./`), symlink entries (never materialised as links), setuid/setgid/sticky bits, NUL names, 10k entries, truncated/empty/non-zip/encrypted/lying-size archives, dir/file name conflicts — all clean errors or safe skips, no panic (exit 3) / abort (134) / hang anywhere in the area.
- `verify_detached`: fail-closed on all 45+ malformed/foreign inputs; untrusted comment never echoed; no slice panic on short lines; error names the gate and the cause.
- `Manifest::load`: strict serde typing, duplicate-key detection, unreadable/dir/loop/invalid-UTF-8 inputs all clean; 20k nesting fast.
- `validate_update_url`: https-only, exact-host allow-list, per-hop redirect re-validation, URL redaction (source-level).
- `$WS/bin/*` untouched (before/after hashes identical); no network left the sandbox (all CLI runs in `unshare -rn`).

## Not reached
- Live self-update flow against the stub server (no loopback override; HTTPS + host allow-list): bad checksum, bad/missing `.minisig`, `STUB_FAIL_ASSET` missing asset, HTML/0-byte/1 MB/zip-as-binary assets, version strings (`v0.0.0`, `v99.0.0`, `notasemver`, same-version), `tag_name`/asset-name injection, foreign download URLs, daemon restart handoff, bricking order.
- Signature accept path (pinned key ≠ test key); valid-format foreign-key signature.
- T7 filesystem faults and RLIMIT envelopes on extraction; zip64 >4 GiB declared sizes; data-descriptor streams; macOS-only bundle verification/swap paths.
